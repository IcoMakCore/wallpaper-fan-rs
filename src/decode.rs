//! Decoders share a weighted admission limit, including work requested by the
//! palette queue. Hold the permit until the last resize, never across a send.
use anyhow::{Context, Result, ensure};
use image::{DynamicImage, ImageFormat, ImageReader, RgbImage, RgbaImage};
use std::{
    fs,
    io::BufReader,
    path::Path,
    sync::{Condvar, Mutex},
};

const MIB: usize = 1024 * 1024;
const BUDGET: usize = 96 * MIB;
static USED: Mutex<usize> = Mutex::new(0);
static FREE: Condvar = Condvar::new();
struct Permit(usize);
impl Permit {
    fn new(bytes: usize) -> Self {
        // An oversized job can run alone. This is a working-set estimate,
        // not an allocation limit for external libraries or the GPU.
        let cost = bytes.min(BUDGET);
        let mut used = USED.lock().unwrap();
        while *used + cost > BUDGET {
            used = FREE.wait(used).unwrap();
        }
        *used += cost;
        Self(cost)
    }
}
impl Drop for Permit {
    fn drop(&mut self) {
        *USED.lock().unwrap() -= self.0;
        FREE.notify_all();
    }
}

pub struct Decoded {
    pub image: DynamicImage,
    pub original: (u32, u32),
    _permit: Permit,
}

// Cover the card for a centre crop, fit the full picture for a preview.
fn ratio((w, h): (u32, u32), (tw, th): (u32, u32), cover: bool) -> f64 {
    let (a, b) = (tw as f64 / w as f64, th as f64 / h as f64);
    if cover { a.max(b) } else { a.min(b) }
}

pub fn read(path: &Path, target: (u32, u32), cover: bool) -> Result<Decoded> {
    let reader = ImageReader::open(path)?.with_guessed_format()?;
    let format = reader.format();
    let original = reader.into_dimensions()?;
    let (w, h) = original;
    let area = u64::from(w) * u64::from(h);
    ensure!(area > 0 && area <= 128_000_000, "Unsupported image size");
    let scale = ratio(original, target, cover).min(1.);
    let output = (area as f64 * scale * scale).ceil() as usize;
    let overhead = output.saturating_mul(10) + 4 * MIB;
    if format == Some(ImageFormat::Jpeg) {
        let size = fs::metadata(path)?.len();
        ensure!(size <= 128 * MIB as u64, "JPEG too large");
        // Account for the compressed input and possible progressive coefficients.
        let permit = Permit::new(overhead + size as usize + area as usize * 3);
        let data = fs::read(path)?;
        let mut decoder = turbojpeg::Decompressor::new()?;
        decoder.set_scan_limit(256)?;
        let header = decoder.read_header(&data)?;
        ensure!(
            (header.width, header.height) == (w as usize, h as usize),
            "JPEG dimensions changed"
        );
        let factor = turbojpeg::ScalingFactor::new(
            if header.is_lossless {
                8
            } else {
                (scale * 8.).ceil() as usize
            },
            8,
        );
        let scaled = header.scaled(factor);
        let (width, height) = (scaled.width, scaled.height);
        let mut dst = turbojpeg::Image {
            width,
            height,
            pitch: width * 3,
            format: turbojpeg::PixelFormat::RGB,
            pixels: vec![0; width * height * 3],
        };
        decoder.set_scaling_factor(factor)?;
        decoder.decompress(&data, dst.as_deref_mut())?;
        let rgb =
            RgbImage::from_raw(width as u32, height as u32, dst.pixels).context("JPEG buffer")?;
        return Ok(Decoded {
            image: rgb.into(),
            original,
            _permit: permit,
        });
    }
    if format == Some(ImageFormat::Png) && scale <= 0.5 {
        let mut decoder = png::Decoder::new(BufReader::new(fs::File::open(path)?));
        decoder.set_transformations(png::Transformations::normalize_to_color8());
        let mut png = decoder.read_info()?;
        ensure!(png.info().size() == original, "PNG dimensions changed");
        if !png.info().interlaced {
            let step = (1. / scale).floor() as u32;
            let (ow, oh) = (w.div_ceil(step), h.div_ceil(step));
            let permit = Permit::new(overhead + ow as usize * oh as usize * 4);
            let image = rows(&mut png, w, h, step)?;
            return Ok(Decoded {
                image,
                original,
                _permit: permit,
            });
        }
    }
    // Interlaced PNG and WebP need their full image in the fallback decoder.
    let permit = Permit::new(overhead + area as usize * 8);
    let image = ImageReader::open(path)?.with_guessed_format()?.decode()?;
    Ok(Decoded {
        image,
        original,
        _permit: permit,
    })
}

// Average boxes as rows arrive. Only a single band of sums is kept.
fn rows<R: std::io::BufRead + std::io::Seek>(
    reader: &mut png::Reader<R>,
    w: u32,
    h: u32,
    step: u32,
) -> Result<DynamicImage> {
    let (ow, oh) = (w.div_ceil(step), h.div_ceil(step));
    let channels = reader.output_color_type().0.samples();
    let mut out = RgbaImage::new(ow, oh);
    let mut sums = vec![[0u32; 4]; ow as usize];
    for y in 0..h {
        let row = reader.next_row()?.context("Truncated PNG")?;
        for (sum, block) in sums
            .iter_mut()
            .zip(row.data().chunks(step as usize * channels))
        {
            for pixel in block.chunks_exact(channels) {
                for (s, &v) in sum.iter_mut().zip(pixel) {
                    *s += v as u32;
                }
            }
        }
        if (y + 1) % step == 0 || y + 1 == h {
            for (x, sum) in sums.iter_mut().enumerate() {
                let n = (w - x as u32 * step).min(step) * (y % step + 1);
                let [r, g, b, a] = sum.map(|v| ((v + n / 2) / n) as u8);
                let rgba = match channels {
                    1 => [r, r, r, 255],
                    2 => [r, r, r, g],
                    3 => [r, g, b, 255],
                    _ => [r, g, b, a],
                };
                out.put_pixel(x as u32, y / step, image::Rgba(rgba));
                *sum = [0; 4];
            }
        }
    }
    reader.finish()?;
    Ok(out.into())
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn scale_preserves_card_coverage_and_preview_aspect() {
        assert_eq!(ratio((4096, 2048), (1024, 1024), true), 0.5);
        assert_eq!(ratio((4096, 2048), (1024, 1024), false), 0.25);
    }

    #[test]
    fn png_partial_blocks_keep_edges_and_alpha() {
        let mut bytes = Vec::new();
        {
            let mut enc = png::Encoder::new(&mut bytes, 3, 3);
            enc.set_color(png::ColorType::Rgba);
            let mut rgba = [0u8; 36];
            rgba[..4].copy_from_slice(&[200, 40, 80, 240]);
            rgba[32..].copy_from_slice(&[40, 50, 60, 70]);
            enc.write_header().unwrap().write_image_data(&rgba).unwrap();
        }
        let mut reader = png::Decoder::new(std::io::Cursor::new(bytes))
            .read_info()
            .unwrap();
        let image = rows(&mut reader, 3, 3, 2).unwrap().into_rgba8();
        assert_eq!(image.dimensions(), (2, 2));
        assert_eq!(image.get_pixel(0, 0).0, [50, 10, 20, 60]);
        assert_eq!(image.get_pixel(1, 1).0, [40, 50, 60, 70]);
    }

    #[test]
    fn scaled_jpeg_keeps_original_dimensions() {
        let file = std::env::temp_dir().join(format!("fan-scale-{}.jpg", std::process::id()));
        RgbImage::new(1920, 1080).save(&file).unwrap();
        let decoded = read(&file, (768, 432), true).unwrap();
        fs::remove_file(file).unwrap();
        assert_eq!(decoded.original, (1920, 1080));
        assert_eq!((decoded.image.width(), decoded.image.height()), (960, 540));
    }
}
