"""Smoke-test the release binary with a private headless Sway or labwc instance."""
import argparse
import os
from pathlib import Path
import shutil
import socket
import struct
import subprocess as sp
import tempfile
import time

parser = argparse.ArgumentParser(description=__doc__)
parser.add_argument("compositor", choices=["sway", "labwc"])
parser.add_argument("--standalone", action="store_true")
parser.add_argument("--binary", type=Path, default=Path("target/release/wallpaper-fan-rs"))
parser.add_argument("--resize", action="store_true")
parser.add_argument("--check-idle", action="store_true")
parser.add_argument("--mode", default="1920x1080")
parser.add_argument("--scale", type=float, default=1.0)
args = parser.parse_args()
width, height = map(int, args.mode.split("x"))
binary = args.binary.resolve(strict=True)
for command in (args.compositor, "magick"):
    if not shutil.which(command):
        raise SystemExit(f"Missing executable: {command}")

with tempfile.TemporaryDirectory(prefix="fan-test-") as tmp:
    home = Path(tmp)
    config, folder = home / "config", home / "pictures"
    config.mkdir()
    folder.mkdir()
    env = dict(os.environ, HOME=tmp, XDG_RUNTIME_DIR=tmp, XDG_CONFIG_HOME=str(config),
               XDG_CACHE_HOME=str(home / "cache"), XDG_STATE_HOME=str(home / "state"),
               XDG_DATA_HOME=str(home / "data"), WLR_HEADLESS_OUTPUTS="1",
               WLR_BACKENDS="headless", WLR_RENDERER="pixman", WLR_LIBINPUT_NO_DEVICES="1")
    for key in ("WAYLAND_DISPLAY", "WAYLAND_SOCKET", "DISPLAY", "SWAYSOCK", "I3SOCK",
                "NIRI_SOCKET", "FAN_CAPTURE", "FAN_INDEX"):
        env.pop(key, None)
    for i, color in enumerate(("navy", "olive", "teal")):
        sp.run(["magick", "-size", "320x180", f"gradient:{color}-coral", folder / f"{i}.png"],
               env=env, check=True)
    if args.compositor == "sway":
        cfg = config / "sway.conf"
        cfg.write_text(f"xwayland disable\noutput * mode {width}x{height} scale {args.scale}\n")
        cmd = ["sway", "-c", cfg]
    else:
        (config / "autostart").touch()
        cmd = ["labwc", "-C", config]
    with tempfile.TemporaryFile() as logs, tempfile.TemporaryFile() as output:
        server = sp.Popen(cmd, env=env, stdout=logs, stderr=logs)
        try:
            for _ in range(100):
                displays = [x for x in home.glob("wayland-*") if x.is_socket()]
                if displays or server.poll() is not None:
                    break
                time.sleep(0.05)
            if not displays:
                logs.seek(0)
                raise RuntimeError(logs.read().decode(errors="replace")[-1200:])
            env.update(WAYLAND_DISPLAY=displays[0].name, LIBGL_ALWAYS_SOFTWARE="1",
                       FAN_DIR=str(folder), FAN_CACHE_DIR=str(home / "thumbs"),
                       FAN_TRACE_LAYOUT="1", FAN_DESIGN="carousel")
            if args.standalone:
                tools = home / "tools"
                tools.mkdir()
                # GdkPixbuf with glycin needs its sandbox even without Noctalia.
                if bwrap := shutil.which("bwrap"):
                    (tools / "bwrap").symlink_to(bwrap)
                env["PATH"] = str(tools)
            capture = home / "frame.png"
            if args.compositor == "sway":
                env["FAN_CAPTURE"] = str(capture)
            client = sp.Popen([binary, "bench"], env=env, stderr=output)
            try:
                addr = home / "wallpaper-fan-rs-test.sock"
                with socket.socket(socket.AF_UNIX, socket.SOCK_DGRAM) as sock:
                    for _ in range(100):
                        if addr.exists() or client.poll() is not None:
                            break
                        time.sleep(0.05)
                    time.sleep(3.0 if args.check_idle else 1.3)
                    if args.resize:
                        display = next(home.glob("sway-ipc*.sock"))
                        sp.run(["swaymsg", "-s", str(display), "output * mode 1600x900 scale 1"],
                               check=True, stdout=sp.DEVNULL)
                        time.sleep(0.7)
                    for msg in ("settings", "settings", "design", "design", "design", "close"):
                        if client.poll() is not None:
                            break
                        sock.sendto(msg.encode(), str(addr))
                        time.sleep(0.3)
                client.wait(timeout=5)
            finally:
                if client.poll() is None:
                    client.kill()
                    client.wait()
            output.seek(0)
            lines = output.read().decode(errors="replace").splitlines()
            if args.check_idle:
                idle = [line for line in lines if line.startswith("frame ")
                        and 1_800_000 < int(line.split()[1]) < 2_800_000]
                assert not idle, f"{len(idle)} unexpected idle frames before opening Settings"
            changes = [s.split()[-1] for s in lines if s.startswith("switch ")]
            if (client.returncode or addr.exists() or changes != ["deck", "fan", "carousel"]
                    or not all(any(s.startswith(prefix) for s in lines)
                               for prefix in ("cards ", "preview ", "palette Ready "))
                    or any("Image error" in s for s in lines)):
                raise RuntimeError([s for s in lines if not s.startswith(("frame ", "bar "))][:25])
            if args.compositor == "sway":
                with capture.open("rb") as frame:
                    frame.seek(16)
                    actual = struct.unpack(">II", frame.read(8))
                assert actual == (width, height), actual
                if args.resize:
                    assert "resize 1600 900" in lines, [s for s in lines if s.startswith("resize")]
                print("Verified framebuffer", actual, "at scale", args.scale)
            print(args.compositor, "OK", next(s for s in lines if s.startswith("GPU ")))
        finally:
            if server.poll() is None:
                server.terminate()
                try:
                    server.wait(timeout=4)
                except sp.TimeoutExpired:
                    server.kill()
                    server.wait()
