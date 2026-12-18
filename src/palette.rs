//! Noctalia's CLI is the single source of Material colors. No template is applied here.
use crate::library::{Item, cache, json};
use serde_json::Value;
use std::{
    fs,
    hash::{DefaultHasher, Hash, Hasher},
    path::PathBuf,
    process::Command,
    sync::mpsc,
    time::{Instant, SystemTime},
};

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum State {
    Pending,
    Checking,
    Ready,
    Unavailable,
    Invalid(&'static str),
}
impl State {
    pub fn invalid(self) -> bool {
        matches!(self, Self::Invalid(_))
    }
    pub fn pending(self) -> bool {
        matches!(self, Self::Pending | Self::Checking)
    }
}
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Profile {
    scheme: String,
    light: bool,
    black: bool,
    pub local: bool,
    pub warning: Option<&'static str>,
}
impl Default for Profile {
    fn default() -> Self {
        Self {
            scheme: "m3-content".into(),
            light: false,
            black: false,
            local: false,
            warning: None,
        }
    }
}
fn query(args: &[&str]) -> Option<String> {
    let out = Command::new("noctalia")
        .arg("msg")
        .args(args)
        .output()
        .ok()?;
    out.status
        .success()
        .then(|| String::from_utf8_lossy(&out.stdout).trim().to_owned())
}
impl Profile {
    pub fn detect() -> Self {
        if !crate::backend::has_tool("noctalia") {
            return Self {
                local: true,
                ..Self::default()
            };
        }
        std::thread::scope(|s| {
            let scheme = s.spawn(|| query(&["color-scheme-get"]));
            let mode = s.spawn(|| query(&["theme-mode-get"]));
            let black = query(&["config-get", "theme.pure_black_dark"]);
            let mut profile = Self::default();
            let source = scheme.join().unwrap();
            let mode = mode.join().unwrap();
            if source.is_none() && mode.is_none() {
                profile.local = true;
                return profile;
            }
            let source = source.unwrap_or_default();
            if let Some(name) = source.strip_prefix("wallpaper ").filter(|s| !s.is_empty()) {
                profile.scheme = name.into();
            } else {
                profile.warning = Some("Wallpaper colors unavailable · showing M3 Content");
            }
            match mode.as_deref() {
                Some("light") => profile.light = true,
                Some("dark") => {}
                _ => profile.warning = Some("Noctalia offline · using dark preview"),
            }
            profile.black = !profile.light && black.as_deref() == Some("true");
            profile
        })
    }
    fn path(&self, item: &Item) -> PathBuf {
        let mut h = DefaultHasher::new();
        (&self.scheme, self.light, self.black, item.thumb.file_name()).hash(&mut h);
        cache()
            .join(if self.local {
                "palettes-local-v2"
            } else {
                "palettes-v1"
            })
            .join(format!("{:016x}.json", h.finish()))
    }
    pub fn restore(&self, item: &mut Item) {
        item.sample = None;
        let data = json(self.path(item));
        if data["incomplete"] == true {
            item.state = State::Invalid("Incomplete image");
        } else if data.is_object() {
            apply(item, &data);
        }
        if self.local && item.state.pending() {
            item.sample = Some(Default::default());
        }
    }
    pub fn inspect(&self, item: &mut Item) {
        let path = &item.path;
        if !path.is_file() {
            item.state = State::Invalid("File missing");
            return;
        }
        if self.local {
            // The thumbnail worker and palette queue share the uncropped sample.
            let slot = item.sample.get_or_insert_with(Default::default).clone();
            if (slot.get().is_some() || item.thumbnail().is_ok())
                && let Some(data) = slot.get()
                && apply(item, data)
            {
                self.store(item, data);
                item.sample = None;
            } else {
                item.state = State::Invalid("Cannot decode image");
            }
            return;
        }
        let mut cmd = Command::new("noctalia");
        cmd.arg("theme").arg(path).args([
            "--scheme",
            &self.scheme,
            if self.light { "--light" } else { "--dark" },
        ]);
        if self.black {
            cmd.arg("--pure-black");
        }
        let Ok(out) = cmd.output() else {
            item.state = State::Unavailable;
            return;
        };
        if !out.status.success() {
            let err = String::from_utf8_lossy(&out.stderr).to_lowercase();
            item.state = if err.contains("truncated") || err.contains("premature end") {
                self.store(item, &serde_json::json!({"incomplete":true}));
                State::Invalid("Incomplete image")
            } else if err.contains("failed to load image") || err.contains("decode") {
                State::Invalid("Damaged or unsupported image")
            } else {
                State::Unavailable
            };
            return;
        }
        let Ok(mut data) = serde_json::from_slice::<Value>(&out.stdout) else {
            item.state = State::Unavailable;
            return;
        };
        if let Ok((w, h)) = image::ImageReader::open(path)
            .and_then(|r| r.with_guessed_format())
            .and_then(|r| r.into_dimensions().map_err(std::io::Error::other))
        {
            data["width"] = w.into();
            data["height"] = h.into();
        }
        if !apply(item, &data) {
            item.state = State::Unavailable;
            return;
        }
        self.store(item, &data);
    }
    fn store(&self, item: &Item, data: &Value) {
        let dest = self.path(item);
        let tmp = dest.with_extension(format!(
            "{}-{:?}.tmp",
            std::process::id(),
            std::thread::current().id()
        ));
        if fs::create_dir_all(dest.parent().unwrap()).is_ok()
            && fs::write(&tmp, data.to_string()).is_ok()
        {
            let _ = fs::rename(&tmp, dest);
        }
    }
}
/// Sample the original without retaining a full-size texture. Group similar
/// pixels into RGB bins so JPEG noise does not split a dominant colour.
pub fn local_palette(img: &image::DynamicImage, (w, h): (u32, u32)) -> Value {
    let small = img.thumbnail(96, 96).into_rgba8();
    let mut bins = [[0u32; 4]; 512];
    for p in small.pixels() {
        if p[3] < 128 {
            continue;
        }
        let bin =
            &mut bins[(p[0] as usize >> 5) * 64 + (p[1] as usize >> 5) * 8 + (p[2] as usize >> 5)];
        bin[0] += 1;
        for k in 0..3 {
            bin[k + 1] += p[k] as u32;
        }
    }
    let [n, r, g, b] = bins.into_iter().max_by_key(|v| v[0]).unwrap();
    let source = [r, g, b].map(|v| v.checked_div(n).unwrap_or(120));
    let tint = |rgb: [u32; 3], base: u32| {
        let [r, g, b] = rgb.map(|c| base + c / 3);
        format!("#{r:02x}{g:02x}{b:02x}")
    };
    let [r, g, b] = source;
    serde_json::json!({
        "source_color": format!("#{r:02x}{g:02x}{b:02x}"),
        "primary": tint(source, 160),
        "secondary": tint([g, b, r], 150),
        "tertiary": tint([b, r, g], 155),
        "primary_container": tint(source, 18),
        "surface": tint(source.map(|c| c / 5), 14),
        "error": "#ffb4ab",
        "on_surface": "#fafafa",
        "on_primary": "#101010",
        "on_secondary": "#101010",
        "on_tertiary": "#101010",
        "on_primary_container": "#ffffff",
        "width": w,
        "height": h
    })
}

fn apply(i: &mut Item, v: &Value) -> bool {
    let mut colors = [0; 12];
    for (dst, name) in colors.iter_mut().zip([
        "primary",
        "secondary",
        "tertiary",
        "primary_container",
        "surface",
        "source_color",
        "on_surface",
        "on_primary",
        "error",
        "on_secondary",
        "on_tertiary",
        "on_primary_container",
    ]) {
        let Some(n) = v[name]
            .as_str()
            .and_then(|s| s.strip_prefix('#'))
            .filter(|s| s.len() == 6)
            .and_then(|s| u32::from_str_radix(s, 16).ok())
        else {
            return false;
        };
        *dst = n;
    }
    i.swatches.copy_from_slice(&colors[..5]);
    i.swatch_ink = [colors[7], colors[9], colors[10], colors[11], colors[6]];
    i.accent = colors[0];
    i.bg = colors[4];
    i.color = colors[5];
    i.ink = colors[6];
    i.on_accent = colors[7];
    i.error_color = colors[8];
    if let (Some(w), Some(h)) = (v["width"].as_i64(), v["height"].as_i64())
        && !i.meta.contains('×')
    {
        i.meta = i.meta.replacen("  ·  ", &format!("  ·  {w} × {h}  ·  "), 1);
    }
    i.state = State::Ready;
    true
}

fn settings_stamp() -> Option<SystemTime> {
    let state = std::env::var_os("XDG_STATE_HOME")
        .map(PathBuf::from)
        .unwrap_or_else(|| crate::library::home().join(".local/state"));
    fs::metadata(state.join("noctalia/settings.toml"))
        .ok()?
        .modified()
        .ok()
}

// Jobs own their inputs. Replacing the queue on reload discards late results.
pub struct Queue {
    stamp: Option<SystemTime>,
    checked: Instant,
    changed: Option<mpsc::Receiver<Profile>>,
    pub profile: Profile,
    sender: mpsc::Sender<(usize, Item)>,
    results: mpsc::Receiver<(usize, Item)>,
    pub running: usize,
}
impl Queue {
    pub fn new(profile: Profile) -> Self {
        let (sender, results) = mpsc::channel();
        Self {
            stamp: settings_stamp(),
            checked: Instant::now(),
            changed: None,
            profile,
            sender,
            results,
            running: 0,
        }
    }
    // A settings change may simply be a wallpaper switch. Only invalidate
    // colors when the actual scheme or appearance changes.
    pub fn refresh(&mut self, items: &mut [Item]) -> bool {
        if self.profile.local && !crate::backend::has_tool("noctalia") {
            return false;
        }
        if let Some(rx) = &self.changed
            && let Ok(profile) = rx.try_recv()
        {
            self.changed = None;
            if self.profile != profile {
                *self = Self::new(profile);
                for i in items {
                    i.state = State::Pending;
                    self.profile.restore(i);
                }
                return true;
            }
        }
        if self.changed.is_none() && self.checked.elapsed().as_millis() >= 800 {
            self.checked = Instant::now();
            let stamp = settings_stamp();
            if stamp != self.stamp {
                self.stamp = stamp;
                let (tx, rx) = mpsc::channel();
                self.changed = Some(rx);
                std::thread::spawn(move || {
                    let _ = tx.send(Profile::detect());
                });
            }
        }
        false
    }
    pub fn update(&mut self, items: &mut [Item], list: &[usize], index: usize) -> Vec<usize> {
        let mut changed = vec![];
        while let Ok((id, item)) = self.results.try_recv() {
            self.running -= 1;
            if items[id].state == State::Checking {
                items[id] = item;
                changed.push(id);
            }
        }
        while self.running < 2 {
            let next = list
                .iter()
                .enumerate()
                .filter(|&(_, &id)| {
                    let item = &items[id];
                    item.state == State::Pending
                })
                .min_by_key(|(j, _)| j.abs_diff(index));
            let Some((_, &id)) = next else { break };
            let mut item = items[id].clone();
            items[id].state = State::Checking;
            self.running += 1;
            let tx = self.sender.clone();
            let profile = self.profile.clone();
            std::thread::spawn(move || {
                profile.inspect(&mut item);
                let _ = tx.send((id, item));
            });
        }
        changed
    }
}
