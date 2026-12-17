"""Offline regression checks. Requires ImageMagick only for fixture creation."""
import json
import shutil
import subprocess as sp
from pathlib import Path
from tempfile import TemporaryDirectory

binary = Path("target/release/wallpaper-fan-rs").resolve(strict=True)
with TemporaryDirectory() as tmp:
    root = Path(tmp)
    images = root / "Pictures"
    images.mkdir()
    cache = root / "cache"
    (root / "empty").mkdir()
    if bwrap := shutil.which("bwrap"):
        (root / "empty/bwrap").symlink_to(bwrap)
    env = dict(PATH=str(root / "empty"), HOME=tmp, FAN_CACHE_DIR=str(cache))

    def prepare(ok=True):
        result = sp.run([binary, "prepare"], env=env, capture_output=True, timeout=15)
        assert (result.returncode == 0) == ok, (result.stdout, result.stderr)
        return result.stdout.decode().strip()

    for size, ext in [("64x128", "png"), ("500x150", "jpg"), ("200x200", "webp")]:
        sp.run(["magick", "-size", size, "xc:red", images / f"red.{ext}"], check=True)
    print(prepare())
    palettes = list((cache / "palettes-local-v1").glob("*.json"))
    assert len(palettes) == 3 and not (cache / "palettes-v1").exists()
    for path in palettes:
        data = json.loads(path.read_text())
        assert data["source_color"].startswith(("#ff", "#fe")), data
    thumbs = list(cache.glob("*.jpg"))
    assert len(thumbs) == 3
    for path in thumbs:
        path.write_bytes(path.read_bytes()[:-32])
    sp.run(["magick", "-size", "8x8", "xc:black", thumbs[0]], check=True)
    palettes[0].write_text("{}")
    print(prepare())
    assert all(p.read_bytes().endswith(b"\xff\xd9") for p in thumbs)
    assert sp.check_output(["magick", "identify", "-format", "%wx%h", thumbs[0]]) == b"768x432"
    assert "primary" in json.loads(palettes[0].read_text())
    stamps = [p.stat().st_mtime_ns for p in thumbs + palettes]
    prepare()
    assert stamps == [p.stat().st_mtime_ns for p in thumbs + palettes]
    (images / "bad.jpg").write_bytes(b"broken")
    assert prepare(False) == "3 ready, 1 errors"
    print("Standalone palette, cache repair, warm reuse and damaged source OK")
