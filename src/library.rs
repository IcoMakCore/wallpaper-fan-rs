use anyhow::{Context, Result};
use image::{ImageFormat, ImageReader, codecs::jpeg::JpegEncoder, imageops::FilterType};
use serde_json::Value;
use std::{
    fs,
    hash::{DefaultHasher, Hash, Hasher},
    path::{Path, PathBuf},
    process::Command,
    sync::{Arc, Mutex, mpsc},
    thread,
};

pub fn expand_dir(d: &str) -> PathBuf {
    d.strip_prefix("~/")
        .map(|p| home().join(p))
        .unwrap_or_else(|| d.into())
}
pub fn home() -> PathBuf {
    std::env::var_os("HOME").unwrap().into()
}
pub fn cache() -> PathBuf {
    std::env::var_os("FAN_CACHE_DIR")
        .map(PathBuf::from)
        .unwrap_or_else(|| home().join(".cache/wallpaper-fan-rs"))
}
pub fn config() -> PathBuf {
    home().join(".config/wallpaper-fan-rs")
}
pub fn json(p: impl AsRef<Path>) -> Value {
    fs::read(p)
        .ok()
        .and_then(|b| serde_json::from_slice(&b).ok())
        .unwrap_or_default()
}
pub fn save(name: &str, v: &Value) -> Result<()> {
    fs::create_dir_all(config())?;
    let tmp = config().join(format!(".{name}.{}", std::process::id()));
    fs::write(&tmp, serde_json::to_vec_pretty(v)?)?;
    fs::rename(tmp, config().join(name))?;
    Ok(())
}
pub fn settings(name: &str) -> Value {
    json(config().join(name))
}
pub fn current() -> Option<PathBuf> {
    crate::backend::current_wallpaper()
}
#[derive(Clone, Debug)]
pub struct Item {
    pub path: PathBuf,
    pub thumb: PathBuf,
    pub name: String,
    pub meta: String,
    pub swatches: [u32; 5],
    pub swatch_ink: [u32; 5],
    pub color: u32,
    pub accent: u32,
    pub on_accent: u32,
    pub error_color: u32,
    pub state: crate::palette::State,
    pub bg: u32,
    pub ink: u32,
    pub modified: u64,
}
impl Item {
    pub fn new(path: PathBuf) -> Option<Self> {
        let ext = path.extension()?.to_str()?.to_ascii_lowercase();
        if !matches!(ext.as_str(), "jpeg" | "jpg" | "png" | "webp") {
            return None;
        }
        let m = path.metadata().ok()?;
        if !m.is_file() {
            return None;
        }
        let name = path.file_name()?.to_string_lossy().to_string();
        let modified = m
            .modified()
            .ok()?
            .duration_since(std::time::UNIX_EPOCH)
            .ok()?
            .as_nanos() as u64;
        let mut h = DefaultHasher::new();
        (&path, m.len(), modified, 768).hash(&mut h);
        let thumb = cache().join(format!("{:016x}.jpg", h.finish()));
        let size = if m.len() < 1048576 {
            format!("{} KB", ((m.len() + 512) / 1024).max(1))
        } else {
            format!("{:.1} MB", m.len() as f32 / 1048576.)
        };
        let meta = format!("{}  ·  {size}", ext.to_uppercase());
        Some(Self {
            path,
            thumb,
            name,
            meta,
            swatch_ink: [0xffffff; 5],
            swatches: [0x52667a; 5],
            color: 0x657481,
            accent: 0xaad7fa,
            on_accent: 0x102836,
            error_color: 0xffb4ab,
            state: crate::palette::State::Pending,
            bg: 0x1e2229,
            ink: 0xebeff5,
            modified,
        })
    }
    pub fn unchanged(&self) -> bool {
        Self::new(self.path.clone()).is_some_and(|latest| latest.thumb == self.thumb)
    }
    pub fn hue(&self) -> i32 {
        let [_, r, g, b] = self.color.to_be_bytes();
        let (r, g, b) = (r as f32, g as f32, b as f32);
        let mx = r.max(g).max(b);
        let d = mx - r.min(g).min(b);
        let hue = if d < 4. {
            7.
        } else if r == mx {
            ((g - b) / d).rem_euclid(6.)
        } else if g == mx {
            (b - r) / d + 2.
        } else {
            (r - g) / d + 4.
        };
        (hue * 10000.) as i32
    }
    fn thumbnail(&self) -> Result<Pixels> {
        fn checked(path: &Path) -> Result<Pixels> {
            anyhow::ensure!(
                fs::metadata(path)?.len() <= 8 * 1024 * 1024,
                "Oversized thumbnail"
            );
            let bytes = fs::read(path)?;
            anyhow::ensure!(bytes.ends_with(&[0xff, 0xd9]), "Incomplete JPEG");
            let img = image::load_from_memory_with_format(&bytes, ImageFormat::Jpeg)
                .context("Corrupt thumbnail")?;
            anyhow::ensure!(
                (img.width(), img.height()) == (768, 432),
                "Wrong thumbnail size"
            );
            let rgba = img.into_rgba8();
            Ok(Pixels {
                w: rgba.width() as i32,
                h: rgba.height() as i32,
                data: rgba.into_raw(),
            })
        }
        // Serialize cache misses per bucket so two workers never decode it twice.
        static LOCKS: [Mutex<()>; 32] = [const { Mutex::new(()) }; 32];
        let mut hash = DefaultHasher::new();
        self.thumb.hash(&mut hash);
        let _guard = LOCKS[hash.finish() as usize % LOCKS.len()].lock().unwrap();
        if let Ok(pix) = checked(&self.thumb) {
            return Ok(pix);
        }
        let tmp = self.thumb.with_extension(format!(
            "{}-{:?}.tmp.jpg",
            std::process::id(),
            thread::current().id()
        ));
        let generate = || -> Result<Pixels> {
            if Command::new("vipsthumbnail")
                .arg(&self.path)
                .args(["--size", "768x432", "--smartcrop", "centre", "-o"])
                .arg(&tmp)
                .stderr(std::process::Stdio::null())
                .status()
                .is_ok_and(|s| s.success())
                && let Ok(pix) = checked(&tmp)
            {
                return Ok(pix);
            }
            let (w, h) = ImageReader::open(&self.path)?
                .with_guessed_format()?
                .into_dimensions()?;
            // Limit the intermediate surface of extreme panoramas.
            anyhow::ensure!(
                w > 0
                    && h > 0
                    && u64::from(w) * 432 <= u64::from(h) * 16384
                    && u64::from(h) * 768 <= u64::from(w) * 16384,
                "Extreme aspect ratio · install libvips"
            );
            let img = ImageReader::open(&self.path)?
                .with_guessed_format()?
                .decode()?;
            let cropped = img.resize_to_fill(768, 432, FilterType::Triangle);
            {
                let mut file = fs::File::create(&tmp)?;
                let mut encoder = JpegEncoder::new_with_quality(&mut file, 85);
                encoder.encode_image(&cropped.to_rgb8())?;
            }
            checked(&tmp)
        };
        let result = generate().and_then(|pix| {
            fs::rename(&tmp, &self.thumb)?;
            Ok(pix)
        });
        if result.is_err() {
            let _ = fs::remove_file(tmp);
        }
        result
    }
    pub fn prepare(&self) -> Result<()> {
        self.thumbnail().map(|_| ()).with_context(|| {
            format!(
                "Cannot prepare {} · check file and cache permissions",
                self.name
            )
        })
    }
}
pub fn scan(dir: &Path, profile: &crate::palette::Profile) -> Result<Vec<Item>> {
    fs::create_dir_all(cache())?;

    let mut items: Vec<_> = fs::read_dir(std::path::absolute(dir)?)
        .with_context(|| format!("Cannot open {}", dir.display()))?
        .flatten()
        .filter_map(|e| Item::new(e.path()))
        .collect();
    for i in &mut items {
        profile.restore(i);
    }
    items.sort_by_cached_key(|a| a.name.to_lowercase());
    Ok(items)
}
pub struct Pixels {
    pub w: i32,
    pub h: i32,
    pub data: Vec<u8>,
}
pub type Key = (usize, bool);
pub fn load(i: &Item, full: bool, w: i32, h: i32) -> Result<Pixels> {
    if !full {
        return i.thumbnail();
    }
    let decoded = ImageReader::open(&i.path)
        .and_then(|r| r.with_guessed_format())
        .map_err(anyhow::Error::from)
        .and_then(|r| r.decode().map_err(anyhow::Error::from));
    match decoded {
        Ok(img) => {
            let (tw, th) = (w.max(1) as u32, h.max(1) as u32);
            let scaled = if img.width() > tw || img.height() > th {
                img.resize(tw, th, FilterType::Triangle)
            } else {
                img
            };
            let rgba = scaled.into_rgba8();
            Ok(Pixels {
                w: rgba.width() as i32,
                h: rgba.height() as i32,
                data: rgba.into_raw(),
            })
        }
        Err(_) => i.thumbnail(),
    }
}
type Jobs = Arc<(
    Mutex<Vec<(Key, Item)>>,
    std::sync::Condvar,
    std::sync::atomic::AtomicBool,
)>;
pub struct Pool {
    work: Jobs,
    pub results: mpsc::Receiver<(Key, Result<Pixels>)>,
}
impl Pool {
    pub fn new(w: i32, h: i32, queued: &[(Key, Item)]) -> Self {
        let work = Arc::new((
            Mutex::new(Vec::<(Key, Item)>::new()),
            std::sync::Condvar::new(),
            std::sync::atomic::AtomicBool::new(false),
        ));
        let (send, results) = mpsc::sync_channel(3);
        for _ in 0..decoder_count(queued) {
            let q = work.clone();
            let tx = send.clone();
            thread::spawn(move || {
                loop {
                    let (key, i) = {
                        let mut jobs = q.0.lock().unwrap();
                        while jobs.is_empty() {
                            if q.2.load(std::sync::atomic::Ordering::Relaxed) {
                                return;
                            }
                            jobs = q.1.wait(jobs).unwrap()
                        }
                        jobs.pop().unwrap()
                    };
                    if tx.send((key, load(&i, key.1, w, h))).is_err() {
                        break;
                    }
                }
            });
        }
        Self { work, results }
    }
    pub fn discard(
        &self,
        ids: &[usize],
        current: Option<usize>,
        loading: &mut std::collections::HashSet<Key>,
    ) {
        self.work.0.lock().unwrap().retain(|(key, _)| {
            let keep = if key.1 {
                current == Some(key.0)
            } else {
                ids.contains(&key.0)
            };
            if !keep {
                loading.remove(key);
            }
            keep
        });
    }
    pub fn push(&self, jobs: Vec<(Key, Item)>) {
        self.work.0.lock().unwrap().extend(jobs);
        self.work.1.notify_all()
    }
}
impl Drop for Pool {
    fn drop(&mut self) {
        let mut queue = self.work.0.lock().unwrap();
        queue.clear();
        self.work
            .2
            .store(true, std::sync::atomic::Ordering::Relaxed);
        self.work.1.notify_all();
    }
}

// Count only the initial visible cards. Later work on a resident pool stays bounded.
fn decoder_count(jobs: &[(Key, Item)]) -> usize {
    if let Some(n) = std::env::var("FAN_WORKERS")
        .ok()
        .and_then(|s| s.parse::<usize>().ok())
        .filter(|n| (1..=8).contains(n))
    {
        return n;
    }
    let missing = jobs
        .iter()
        .filter(|((_, full), item)| !*full && !item.thumb.is_file())
        .take(6)
        .count();
    let cores = thread::available_parallelism().map_or(2, |c| c.get());
    auto_workers(cores, missing)
}
fn auto_workers(cores: usize, missing: usize) -> usize {
    let target = if missing >= 6 {
        6
    } else if missing >= 3 {
        3
    } else {
        2
    };
    target.min(cores.saturating_sub(1).max(1))
}
#[cfg(test)]
mod tests {
    #[test]
    fn pool_budget() {
        for (cores, missing, expected) in
            [(16, 15, 6), (16, 0, 2), (4, 10, 3), (1, 10, 1), (8, 4, 3)]
        {
            assert_eq!(super::auto_workers(cores, missing), expected);
        }
    }
}
