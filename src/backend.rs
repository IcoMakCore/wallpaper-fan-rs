//! Independent wallpaper backend detection, state tracking, and clipboard helpers.
use anyhow::{Context, Result, anyhow, ensure};
use std::{
    env, fs,
    io::Write,
    os::unix::fs::PermissionsExt,
    path::{Path, PathBuf},
    process::{Command, Stdio},
    thread,
    time::Duration,
};

pub const AUTO_COMMAND: &str = "auto";

pub fn has_tool(name: &str) -> bool {
    let Some(paths) = env::var_os("PATH") else {
        return false;
    };
    env::split_paths(&paths).any(|dir| {
        let p = dir.join(name);
        fs::metadata(&p)
            .map(|m| m.is_file() && (m.permissions().mode() & 0o111 != 0))
            .unwrap_or(false)
    })
}

pub fn state_dir() -> PathBuf {
    env::var_os("XDG_STATE_HOME")
        .filter(|s| !s.is_empty())
        .map(PathBuf::from)
        .unwrap_or_else(|| crate::library::home().join(".local/state"))
        .join("wallpaper-fan-rs")
}

pub fn runtime_dir() -> Result<PathBuf> {
    if let Some(dir) = env::var_os("XDG_RUNTIME_DIR").filter(|s| !s.is_empty()) {
        return Ok(PathBuf::from(dir));
    }
    let uid = unsafe { libc::geteuid() };
    let fallback = PathBuf::from(format!("/tmp/wallpaper-fan-rs-{uid}"));
    fs::create_dir_all(&fallback)?;
    let _ = fs::set_permissions(&fallback, fs::Permissions::from_mode(0o700));
    Ok(fallback)
}

pub fn record_current(path: &Path) {
    let dir = state_dir();
    if fs::create_dir_all(&dir).is_err() {
        return;
    }
    let tmp = dir.join(format!(".current.{}", std::process::id()));
    if fs::write(&tmp, path.to_string_lossy().as_bytes()).is_ok() {
        let _ = fs::rename(&tmp, dir.join("current"));
    }
}

pub fn noctalia_running() -> bool {
    if !has_tool("noctalia") {
        return false;
    }
    Command::new("noctalia")
        .args(["msg", "theme-mode-get"])
        .stdout(Stdio::null())
        .stderr(Stdio::null())
        .status()
        .is_ok_and(|s| s.success())
}

pub fn current_wallpaper() -> Option<PathBuf> {
    if has_tool("noctalia")
        && let Ok(out) = Command::new("noctalia")
            .args(["msg", "wallpaper-get"])
            .output()
        && out.status.success()
    {
        let text = String::from_utf8_lossy(&out.stdout).trim().to_owned();
        if !text.is_empty() {
            return Some(PathBuf::from(text));
        }
    }
    let saved = fs::read_to_string(state_dir().join("current")).ok()?;
    let trimmed = saved.trim();
    (!trimmed.is_empty()).then(|| PathBuf::from(trimmed))
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Backend {
    Noctalia,
    Awww,
    Swww,
    Hyprpaper,
    Kde,
    Gnome,
    Cinnamon,
    Mate,
    Xfce,
    Sway,
    Swaybg,
    Wbg,
    Feh,
    Xwallpaper,
    Nitrogen,
    Hsetroot,
}

impl Backend {
    pub fn name(self) -> &'static str {
        match self {
            Self::Noctalia => "noctalia",
            Self::Awww => "awww",
            Self::Swww => "swww",
            Self::Hyprpaper => "hyprpaper",
            Self::Kde => "KDE Plasma",
            Self::Gnome => "GNOME",
            Self::Cinnamon => "Cinnamon",
            Self::Mate => "MATE",
            Self::Xfce => "XFCE",
            Self::Sway => "swaybg (Sway)",
            Self::Swaybg => "swaybg",
            Self::Wbg => "wbg",
            Self::Feh => "feh",
            Self::Xwallpaper => "xwallpaper",
            Self::Nitrogen => "nitrogen",
            Self::Hsetroot => "hsetroot",
        }
    }
}

fn desktop_contains(needle: &str) -> bool {
    let check = |key: &str| {
        env::var(key)
            .ok()
            .is_some_and(|v| v.to_ascii_lowercase().contains(needle))
    };
    check("XDG_CURRENT_DESKTOP") || check("DESKTOP_SESSION")
}

fn cmd_ok(program: &str, args: &[&str]) -> bool {
    Command::new(program)
        .args(args)
        .stdout(Stdio::null())
        .stderr(Stdio::null())
        .status()
        .is_ok_and(|s| s.success())
}

pub fn detect_backend() -> Option<Backend> {
    detect_with_noctalia(noctalia_running())
}
pub fn detect_with_noctalia(running: bool) -> Option<Backend> {
    let is_wayland = env::var_os("WAYLAND_DISPLAY").is_some_and(|v| !v.is_empty());
    let is_x11 = env::var_os("DISPLAY").is_some_and(|v| !v.is_empty());

    // 1. Running wallpaper daemons / shells first
    if running {
        return Some(Backend::Noctalia);
    }
    if is_wayland && has_tool("awww") && cmd_ok("awww", &["query"]) {
        return Some(Backend::Awww);
    }
    if is_wayland && has_tool("swww") && cmd_ok("swww", &["query"]) {
        return Some(Backend::Swww);
    }
    if is_wayland
        && env::var_os("HYPRLAND_INSTANCE_SIGNATURE").is_some()
        && has_tool("hyprctl")
        && cmd_ok("hyprctl", &["hyprpaper", "listloaded"])
    {
        return Some(Backend::Hyprpaper);
    }

    // 2. Full Desktop Environments
    if desktop_contains("kde") && has_tool("plasma-apply-wallpaperimage") {
        return Some(Backend::Kde);
    }
    if (desktop_contains("gnome") || desktop_contains("budgie") || desktop_contains("unity"))
        && has_tool("gsettings")
    {
        return Some(Backend::Gnome);
    }
    if desktop_contains("cinnamon") && has_tool("gsettings") {
        return Some(Backend::Cinnamon);
    }
    if desktop_contains("mate") && has_tool("gsettings") {
        return Some(Backend::Mate);
    }
    if desktop_contains("xfce") && has_tool("xfconf-query") {
        return Some(Backend::Xfce);
    }

    // 3. Standalone Wayland compositors
    if is_wayland && env::var_os("SWAYSOCK").is_some() && has_tool("swaymsg") {
        return Some(Backend::Sway);
    }
    if is_wayland && has_tool("swaybg") {
        return Some(Backend::Swaybg);
    }
    if is_wayland && has_tool("wbg") {
        return Some(Backend::Wbg);
    }

    // 4. Standalone X11 window managers
    if is_x11 && has_tool("feh") {
        return Some(Backend::Feh);
    }
    if is_x11 && has_tool("xwallpaper") {
        return Some(Backend::Xwallpaper);
    }
    if is_x11 && has_tool("nitrogen") {
        return Some(Backend::Nitrogen);
    }
    if is_x11 && has_tool("hsetroot") {
        return Some(Backend::Hsetroot);
    }

    // 5. Fallback if Wayland/X11 env wasn't set as expected or daemon not started yet
    if has_tool("awww") {
        return Some(Backend::Awww);
    }
    if has_tool("swww") {
        return Some(Backend::Swww);
    }
    if has_tool("swaybg") {
        return Some(Backend::Swaybg);
    }
    if has_tool("feh") {
        return Some(Backend::Feh);
    }
    if has_tool("xwallpaper") {
        return Some(Backend::Xwallpaper);
    }
    if has_tool("nitrogen") {
        return Some(Backend::Nitrogen);
    }
    None
}

fn file_uri(path: &Path) -> String {
    let mut uri = String::from("file://");
    for byte in path.as_os_str().as_encoded_bytes() {
        match *byte {
            b'A'..=b'Z' | b'a'..=b'z' | b'0'..=b'9' | b'/' | b'-' | b'_' | b'.' | b'~' => {
                uri.push(*byte as char);
            }
            b => {
                use std::fmt::Write;
                let _ = write!(uri, "%{b:02X}");
            }
        }
    }
    uri
}

fn run_checked(program: &str, args: &[&str], path_arg: Option<&Path>) -> Result<()> {
    let mut cmd = Command::new(program);
    cmd.args(args);
    if let Some(p) = path_arg {
        cmd.arg(p);
    }
    let status = cmd
        .stdout(Stdio::null())
        .stderr(Stdio::null())
        .status()
        .map_err(|e| anyhow!("Cannot start {program} · {e}"))?;
    ensure!(status.success(), "{program} failed ({status})");
    Ok(())
}

fn spawn_daemon_bg(program: &str, args: &[&str], path: &Path) -> Result<()> {
    let pid_file = state_dir().join("bg.pid");
    let old = fs::read_to_string(&pid_file).ok();

    let mut cmd = Command::new(program);
    for a in args {
        if *a == "{}" {
            cmd.arg(path);
        } else {
            cmd.arg(a);
        }
    }
    let child = cmd
        .stdin(Stdio::null())
        .stdout(Stdio::null())
        .stderr(Stdio::null())
        .spawn()
        .map_err(|e| anyhow!("Cannot start {program} · {e}"))?;
    let new_pid = child.id();

    let dir = state_dir();
    let _ = fs::create_dir_all(&dir);
    let _ = fs::write(&pid_file, format!("{new_pid} {program}"));

    if let Some(prev) = old {
        let mut parts = prev.split_whitespace();
        if let (Some(pid_str), Some(prev_name)) = (parts.next(), parts.next())
            && let Ok(pid) = pid_str.parse::<i32>()
            && pid > 1
            && pid as u32 != new_pid
        {
            let comm = fs::read_to_string(format!("/proc/{pid}/comm")).unwrap_or_default();
            if comm.trim() == prev_name {
                thread::sleep(Duration::from_millis(120));
                unsafe {
                    libc::kill(pid, libc::SIGTERM);
                }
            }
        }
    }
    Ok(())
}

pub fn apply_auto(path: &Path) -> Result<()> {
    let backend = detect_backend().ok_or_else(|| {
        anyhow!("No wallpaper tool found · install swww, swaybg, feh or set a command in Settings")
    })?;
    match backend {
        Backend::Noctalia => {
            if current_wallpaper().as_deref() == Some(path) {
                return Ok(());
            }
            run_checked("noctalia", &["msg", "wallpaper-set"], Some(path))?;
        }
        Backend::Awww => {
            run_checked("awww", &["img"], Some(path))?;
        }
        Backend::Swww => {
            run_checked("swww", &["img"], Some(path))?;
        }
        Backend::Hyprpaper => {
            let arg = format!(",{}", path.display());
            if run_checked("hyprctl", &["hyprpaper", "reload", &arg], None).is_err() {
                run_checked("hyprctl", &["hyprpaper", "preload"], Some(path))?;
                run_checked("hyprctl", &["hyprpaper", "wallpaper", &arg], None)?;
            }
        }
        Backend::Kde => {
            run_checked("plasma-apply-wallpaperimage", &[], Some(path))?;
        }
        Backend::Gnome => {
            let uri = file_uri(path);
            run_checked(
                "gsettings",
                &["set", "org.gnome.desktop.background", "picture-uri", &uri],
                None,
            )?;
            let _ = run_checked(
                "gsettings",
                &[
                    "set",
                    "org.gnome.desktop.background",
                    "picture-uri-dark",
                    &uri,
                ],
                None,
            );
        }
        Backend::Cinnamon => {
            let uri = file_uri(path);
            run_checked(
                "gsettings",
                &[
                    "set",
                    "org.cinnamon.desktop.background",
                    "picture-uri",
                    &uri,
                ],
                None,
            )?;
        }
        Backend::Mate => {
            run_checked(
                "gsettings",
                &["set", "org.mate.background", "picture-filename"],
                Some(path),
            )?;
        }
        Backend::Xfce => {
            let out = Command::new("xfconf-query")
                .args(["-c", "xfce4-desktop", "-l"])
                .output()
                .context("Cannot query xfce4-desktop")?;
            ensure!(out.status.success(), "xfconf-query failed");
            let mut applied = 0;
            for line in String::from_utf8_lossy(&out.stdout).lines() {
                if line.ends_with("/last-image") {
                    run_checked(
                        "xfconf-query",
                        &["-c", "xfce4-desktop", "-p", line, "-s"],
                        Some(path),
                    )?;
                    applied += 1;
                }
            }
            ensure!(applied > 0, "No XFCE desktop backdrop property found");
        }
        Backend::Sway => {
            let escaped = path
                .to_string_lossy()
                .replace('\\', "\\\\")
                .replace('"', "\\\"");
            let rule = format!("output * bg \"{escaped}\" fill");
            run_checked("swaymsg", &["--", &rule], None)?;
        }
        Backend::Swaybg => {
            spawn_daemon_bg("swaybg", &["-i", "{}", "-m", "fill"], path)?;
        }
        Backend::Wbg => {
            spawn_daemon_bg("wbg", &["{}"], path)?;
        }
        Backend::Feh => {
            run_checked("feh", &["--bg-fill"], Some(path))?;
        }
        Backend::Xwallpaper => {
            run_checked("xwallpaper", &["--zoom"], Some(path))?;
        }
        Backend::Nitrogen => {
            run_checked("nitrogen", &["--set-zoom-fill", "--save"], Some(path))?;
        }
        Backend::Hsetroot => {
            run_checked("hsetroot", &["-cover"], Some(path))?;
        }
    }
    record_current(path);
    Ok(())
}

pub fn copy_clipboard(text: &str) -> Result<()> {
    let wayland = env::var_os("WAYLAND_DISPLAY").is_some_and(|v| !v.is_empty());
    if wayland && has_tool("wl-copy") {
        let status = Command::new("wl-copy")
            .arg("--")
            .arg(text)
            .status()
            .context("wl-copy failed")?;
        ensure!(status.success(), "wl-copy failed");
        return Ok(());
    }
    let tools: &[(&str, &[&str])] = &[
        ("xclip", &["-selection", "clipboard"]),
        ("xsel", &["--clipboard", "--input"]),
        ("wl-copy", &[]),
    ];
    for &(prog, args) in tools {
        if has_tool(prog)
            && let Ok(mut child) = Command::new(prog)
                .args(args)
                .stdin(Stdio::piped())
                .stdout(Stdio::null())
                .stderr(Stdio::null())
                .spawn()
        {
            if let Some(mut stdin) = child.stdin.take() {
                let _ = stdin.write_all(text.as_bytes());
            }
            if child.wait().is_ok_and(|s| s.success()) {
                return Ok(());
            }
        }
    }
    Err(anyhow!(
        "Clipboard unavailable · install wl-clipboard or xclip"
    ))
}

pub fn paste_clipboard() -> Result<String> {
    let wayland = env::var_os("WAYLAND_DISPLAY").is_some_and(|v| !v.is_empty());
    let tools: &[(&str, &[&str])] = if wayland {
        &[
            ("wl-paste", &["--no-newline"]),
            ("xclip", &["-selection", "clipboard", "-o"]),
            ("xsel", &["--clipboard", "--output"]),
        ]
    } else {
        &[
            ("xclip", &["-selection", "clipboard", "-o"]),
            ("xsel", &["--clipboard", "--output"]),
            ("wl-paste", &["--no-newline"]),
        ]
    };
    for &(prog, args) in tools {
        if has_tool(prog)
            && let Ok(out) = Command::new(prog).args(args).output()
            && out.status.success()
        {
            return Ok(String::from_utf8_lossy(&out.stdout)
                .trim_end_matches(['\r', '\n'])
                .to_owned());
        }
    }
    Err(anyhow!(
        "Clipboard unavailable · install wl-clipboard or xclip"
    ))
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn file_uri_encodes_spaces_and_special_chars() {
        assert_eq!(
            file_uri(Path::new("/home/user/My Walls/a#1 100%.jpg")),
            "file:///home/user/My%20Walls/a%231%20100%25.jpg"
        );
    }
}
