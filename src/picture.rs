//! Image compression in two modes:
//!
//! * `Lossless`: every pixel stays identical. PNGs are re-packed with oxipng,
//!   JPEGs lose only metadata (camera data, GPS, thumbnails) while keeping
//!   orientation and colour profile, BMP/TIFF become PNG.
//! * `Visual`: no visible difference. JPEGs are re-encoded at high quality,
//!   PNGs are reduced to a palette only when the result measures as
//!   visually identical (PSNR check); otherwise we fall back to lossless.
//!
//! The result is written next to the original only if it is actually smaller.

use image::codecs::jpeg::JpegDecoder;
use image::{DynamicImage, ImageDecoder, ImageFormat};
use serde::{Deserialize, Serialize};
use std::io::Cursor;
use std::path::{Path, PathBuf};

pub const IMAGE_EXTS: &[&str] = &["jpg", "jpeg", "jfif", "png", "bmp", "tif", "tiff"];

/// Re-encode quality for "no visible difference" JPEGs.
const JPEG_QUALITY: u8 = 85;
/// Palette PNGs are accepted only above this PSNR (dB); beyond ~40 dB
/// differences are not visible at normal viewing.
const MIN_PALETTE_PSNR: f64 = 40.0;

#[derive(Deserialize, Clone, Copy, Debug, PartialEq)]
#[serde(rename_all = "lowercase")]
pub enum Mode {
    Lossless,
    Visual,
}

#[derive(Serialize, Clone, Debug)]
#[serde(rename_all = "camelCase")]
pub struct ImageInfo {
    pub width: u32,
    pub height: u32,
    pub size_bytes: u64,
}

#[derive(Serialize, Clone, Debug)]
#[serde(rename_all = "camelCase")]
pub struct ImageOutcome {
    pub output: Option<String>,
    pub size_bytes: u64,
    pub original_bytes: u64,
    /// Nothing smaller could be produced; no file was written.
    pub already_optimal: bool,
    /// True when pixels are bit-identical to the original.
    pub lossless: bool,
}

pub fn inspect(path: &Path) -> Result<ImageInfo, String> {
    let (width, height) = image::image_dimensions(path).map_err(|_| "not_image".to_string())?;
    let size_bytes = std::fs::metadata(path).map(|m| m.len()).unwrap_or(0);
    Ok(ImageInfo { width, height, size_bytes })
}

pub fn compress(path: &Path, mode: Mode) -> Result<ImageOutcome, String> {
    let data = std::fs::read(path).map_err(|e| e.to_string())?;
    let original_bytes = data.len() as u64;
    let format = image::guess_format(&data).map_err(|_| "not_image".to_string())?;

    let (bytes, ext, lossless) = match format {
        ImageFormat::Jpeg => {
            let stripped = jpeg_strip(&data)?;
            match mode {
                Mode::Lossless => (stripped, "jpg", true),
                Mode::Visual => {
                    let visual = jpeg_visual(&data)?;
                    if visual.len() < stripped.len() { (visual, "jpg", false) } else { (stripped, "jpg", true) }
                }
            }
        }
        ImageFormat::Png => png_pipeline(&data, mode)?,
        ImageFormat::Bmp | ImageFormat::Tiff => {
            let img = image::load_from_memory(&data).map_err(|_| "not_image".to_string())?;
            png_pipeline(&encode_png(&img)?, mode)?
        }
        _ => return Err("unsupported_image".into()),
    };

    if bytes.len() as u64 >= original_bytes {
        return Ok(ImageOutcome { output: None, size_bytes: original_bytes, original_bytes, already_optimal: true, lossless: true });
    }
    let out = unique_output(path, ext);
    std::fs::write(&out, &bytes).map_err(|e| e.to_string())?;
    Ok(ImageOutcome {
        output: Some(out.to_string_lossy().into_owned()),
        size_bytes: bytes.len() as u64,
        original_bytes,
        already_optimal: false,
        lossless,
    })
}

fn unique_output(input: &Path, ext: &str) -> PathBuf {
    let dir = input.parent().unwrap_or(Path::new("."));
    let stem = input.file_stem().map(|s| s.to_string_lossy().into_owned()).unwrap_or_else(|| "image".into());
    let mut out = dir.join(format!("{stem}_min.{ext}"));
    let mut n = 2;
    while out.exists() {
        out = dir.join(format!("{stem}_min ({n}).{ext}"));
        n += 1;
    }
    out
}

// ---------------------------------------------------------------- JPEG

/// EXIF orientation (1..=8) of a JPEG, if it has one.
fn exif_orientation(data: &[u8]) -> Option<u16> {
    let exif = exif::Reader::new().read_from_container(&mut Cursor::new(data)).ok()?;
    let field = exif.get_field(exif::Tag::Orientation, exif::In::PRIMARY)?;
    field.value.get_uint(0).map(|v| v as u16).filter(|v| (1..=8).contains(v))
}

/// Payload of an APP1 segment ("Exif\0\0" + TIFF) holding only the orientation tag.
fn minimal_exif(orientation: u16) -> Vec<u8> {
    let mut p = b"Exif\0\0".to_vec();
    p.extend_from_slice(b"MM\0\x2a\0\0\0\x08"); // big-endian TIFF, IFD0 at offset 8
    p.extend_from_slice(&1u16.to_be_bytes()); // one entry
    p.extend_from_slice(&0x0112u16.to_be_bytes()); // Orientation
    p.extend_from_slice(&3u16.to_be_bytes()); // SHORT
    p.extend_from_slice(&1u32.to_be_bytes()); // count
    p.extend_from_slice(&orientation.to_be_bytes());
    p.extend_from_slice(&[0, 0]);
    p.extend_from_slice(&0u32.to_be_bytes()); // no next IFD
    p
}

fn segment(marker: u8, payload: &[u8]) -> Vec<u8> {
    let mut s = vec![0xFF, marker];
    s.extend_from_slice(&((payload.len() + 2) as u16).to_be_bytes());
    s.extend_from_slice(payload);
    s
}

/// Drops metadata segments from a JPEG without touching the compressed image.
/// Keeps JFIF, the ICC colour profile, Adobe colour-transform info and the
/// orientation (re-written as a minimal EXIF block).
pub fn jpeg_strip(d: &[u8]) -> Result<Vec<u8>, String> {
    let bad = || "not_image".to_string();
    if d.len() < 4 || d[0] != 0xFF || d[1] != 0xD8 {
        return Err(bad());
    }
    let orientation = exif_orientation(d).filter(|&o| o != 1);
    let mut out = vec![0xFF, 0xD8];
    let mut wrote_orientation = false;
    let mut i = 2;
    loop {
        if i + 2 > d.len() || d[i] != 0xFF {
            return Err(bad());
        }
        // skip fill bytes
        while i + 2 <= d.len() && d[i + 1] == 0xFF {
            i += 1;
        }
        if i + 2 > d.len() {
            return Err(bad());
        }
        let m = d[i + 1];
        match m {
            0xDA => {
                // start of scan: the rest is image data, copy verbatim
                out.extend_from_slice(&d[i..]);
                return Ok(out);
            }
            0xD9 => {
                out.extend_from_slice(&d[i..i + 2]);
                return Ok(out);
            }
            0x01 | 0xD0..=0xD7 => {
                out.extend_from_slice(&d[i..i + 2]);
                i += 2;
                continue;
            }
            _ => {}
        }
        if i + 4 > d.len() {
            return Err(bad());
        }
        let len = u16::from_be_bytes([d[i + 2], d[i + 3]]) as usize;
        let end = i + 2 + len;
        if len < 2 || end > d.len() {
            return Err(bad());
        }
        let payload = &d[i + 4..end];
        let keep = match m {
            0xE0 => payload.starts_with(b"JFIF\0"),
            0xE1 => {
                if let (Some(o), false) = (orientation, wrote_orientation) {
                    if payload.starts_with(b"Exif\0\0") {
                        out.extend_from_slice(&segment(0xE1, &minimal_exif(o)));
                        wrote_orientation = true;
                    }
                }
                false
            }
            0xE2 => payload.starts_with(b"ICC_PROFILE\0"),
            0xEE => true, // Adobe: needed to decode CMYK / RGB JPEGs correctly
            0xE3..=0xED | 0xEF | 0xFE => false,
            _ => true,
        };
        if keep {
            out.extend_from_slice(&d[i..end]);
        }
        i = end;
    }
}

/// High-quality re-encode, keeping orientation and colour profile.
fn jpeg_visual(data: &[u8]) -> Result<Vec<u8>, String> {
    let mut decoder = JpegDecoder::new(Cursor::new(data)).map_err(|_| "not_image".to_string())?;
    let icc = decoder.icc_profile().ok().flatten();
    let img = DynamicImage::from_decoder(decoder).map_err(|_| "not_image".to_string())?;
    let rgb = img.to_rgb8();
    let (w, h) = rgb.dimensions();
    if w > u16::MAX as u32 || h > u16::MAX as u32 {
        return Err("unsupported_image".into());
    }

    let mut out = Vec::new();
    let mut enc = jpeg_encoder::Encoder::new(&mut out, JPEG_QUALITY);
    enc.set_optimized_huffman_tables(true);
    enc.set_progressive(true);
    if let Some(o) = exif_orientation(data).filter(|&o| o != 1) {
        enc.add_app_segment(1, &minimal_exif(o)).map_err(|e| e.to_string())?;
    }
    if let Some(icc) = icc {
        enc.add_icc_profile(&icc).map_err(|e| e.to_string())?;
    }
    enc.encode(rgb.as_raw(), w as u16, h as u16, jpeg_encoder::ColorType::Rgb)
        .map_err(|e| e.to_string())?;
    Ok(out)
}

// ---------------------------------------------------------------- PNG

fn encode_png(img: &DynamicImage) -> Result<Vec<u8>, String> {
    let mut out = Cursor::new(Vec::new());
    img.write_to(&mut out, ImageFormat::Png).map_err(|e| e.to_string())?;
    Ok(out.into_inner())
}

fn oxipng_options() -> oxipng::Options {
    let mut o = oxipng::Options::from_preset(2);
    o.strip = oxipng::StripChunks::Safe;
    o
}

fn png_lossless(png: &[u8]) -> Result<Vec<u8>, String> {
    oxipng::optimize_from_memory(png, &oxipng_options()).map_err(|e| e.to_string())
}

/// Returns (bytes, extension, lossless).
fn png_pipeline(png: &[u8], mode: Mode) -> Result<(Vec<u8>, &'static str, bool), String> {
    let lossless = png_lossless(png)?;
    if mode == Mode::Lossless {
        return Ok((lossless, "png", true));
    }
    let img = image::load_from_memory_with_format(png, ImageFormat::Png).map_err(|_| "not_image".to_string())?;
    match palette_png(&img)? {
        Some(p) if p.len() < lossless.len() => Ok((p, "png", false)),
        _ => Ok((lossless, "png", true)),
    }
}

fn psnr(a: &[u8], b: &[u8]) -> f64 {
    let mse = a.iter().zip(b).map(|(&x, &y)| (x as f64 - y as f64).powi(2)).sum::<f64>() / a.len().max(1) as f64;
    if mse == 0.0 { f64::INFINITY } else { 10.0 * (255.0f64 * 255.0 / mse).log10() }
}

/// 256-colour palette version, or None if it would be visibly different.
fn palette_png(img: &DynamicImage) -> Result<Option<Vec<u8>>, String> {
    let rgba = img.to_rgba8();
    let (w, h) = rgba.dimensions();
    let px = rgba.as_raw();

    let nq = color_quant::NeuQuant::new(10, 256, px);
    let map = nq.color_map_rgba();
    let indices: Vec<u8> = px.chunks_exact(4).map(|p| nq.index_of(p) as u8).collect();

    let rebuilt: Vec<u8> = indices.iter().flat_map(|&i| map[i as usize * 4..i as usize * 4 + 4].to_vec()).collect();
    if psnr(px, &rebuilt) < MIN_PALETTE_PSNR {
        return Ok(None);
    }

    let palette: Vec<u8> = map.chunks_exact(4).flat_map(|c| [c[0], c[1], c[2]]).collect();
    let alpha: Vec<u8> = map.chunks_exact(4).map(|c| c[3]).collect();
    let mut raw = Vec::new();
    {
        let mut enc = png::Encoder::new(&mut raw, w, h);
        enc.set_color(png::ColorType::Indexed);
        enc.set_depth(png::BitDepth::Eight);
        enc.set_palette(palette);
        if alpha.iter().any(|&a| a < 255) {
            enc.set_trns(alpha);
        }
        let mut writer = enc.write_header().map_err(|e| e.to_string())?;
        writer.write_image_data(&indices).map_err(|e| e.to_string())?;
    }
    png_lossless(&raw).map(Some)
}

#[cfg(test)]
mod tests {
    use super::*;
    use image::{Rgb, RgbImage, Rgba, RgbaImage};

    fn tmp(name: &str) -> PathBuf {
        let dir = std::env::temp_dir().join(format!("fitclip-img-{}-{name}", std::process::id()));
        let _ = std::fs::remove_dir_all(&dir);
        std::fs::create_dir_all(&dir).unwrap();
        dir
    }

    /// Smooth gradient "photo" with some texture.
    fn photo(w: u32, h: u32) -> RgbImage {
        RgbImage::from_fn(w, h, |x, y| {
            let n = ((x * 7919 + y * 104729) % 23) as u8;
            Rgb([(x * 255 / w) as u8 ^ n, (y * 255 / h) as u8, ((x + y) * 127 / (w + h)) as u8 + n])
        })
    }

    /// A camera-style JPEG: quality 98 plus a fat EXIF block with orientation 6.
    fn camera_jpeg() -> Vec<u8> {
        let img = photo(640, 480);
        let mut buf = Vec::new();
        let mut enc = jpeg_encoder::Encoder::new(&mut buf, 98);
        let mut exif = minimal_exif(6);
        exif.extend(std::iter::repeat(0u8).take(30_000)); // stand-in for maker notes / thumbnail
        enc.add_app_segment(1, &exif).unwrap();
        enc.add_app_segment(13, &[7u8; 5_000]).unwrap(); // Photoshop block
        enc.encode(img.as_raw(), 640, 480, jpeg_encoder::ColorType::Rgb).unwrap();
        buf
    }

    #[test]
    fn jpeg_strip_keeps_pixels_and_orientation() {
        let src = camera_jpeg();
        let out = jpeg_strip(&src).unwrap();
        assert!(out.len() + 30_000 < src.len(), "metadata should be gone: {} -> {}", src.len(), out.len());
        assert_eq!(exif_orientation(&out), Some(6));
        let a = image::load_from_memory(&src).unwrap().to_rgb8();
        let b = image::load_from_memory(&out).unwrap().to_rgb8();
        assert_eq!(a.as_raw(), b.as_raw(), "lossless mode must not change pixels");
    }

    #[test]
    fn jpeg_visual_is_much_smaller_and_close() {
        let src = camera_jpeg();
        let out = jpeg_visual(&src).unwrap();
        assert!(out.len() * 2 < src.len(), "{} -> {}", src.len(), out.len());
        assert_eq!(exif_orientation(&out), Some(6));
        let a = image::load_from_memory(&src).unwrap().to_rgb8();
        let b = image::load_from_memory(&out).unwrap().to_rgb8();
        assert!(psnr(a.as_raw(), b.as_raw()) > 30.0);
    }

    #[test]
    fn png_lossless_is_pixel_identical() {
        use image::ImageEncoder;
        let img = DynamicImage::ImageRgb8(photo(300, 200));
        // deliberately badly compressed source
        let mut raw = Vec::new();
        image::codecs::png::PngEncoder::new_with_quality(&mut raw, image::codecs::png::CompressionType::Fast, image::codecs::png::FilterType::NoFilter)
            .write_image(img.as_bytes(), 300, 200, image::ExtendedColorType::Rgb8)
            .unwrap();
        let out = png_lossless(&raw).unwrap();
        assert!(out.len() < raw.len());
        let back = image::load_from_memory(&out).unwrap().to_rgb8();
        assert_eq!(back.as_raw(), img.to_rgb8().as_raw());
    }

    #[test]
    fn flat_graphics_png_goes_to_palette() {
        // A UI-screenshot-like image: few flat colours with alpha.
        let img = DynamicImage::ImageRgba8(RgbaImage::from_fn(400, 300, |x, y| match (x / 50 + y / 50) % 4 {
            0 => Rgba([30, 35, 40, 255]),
            1 => Rgba([255, 194, 14, 255]),
            2 => Rgba([228, 231, 234, 200]),
            _ => Rgba([0, 0, 0, 0]),
        }));
        let png = encode_png(&img).unwrap();
        let (out, _, lossless) = png_pipeline(&png, Mode::Visual).unwrap();
        assert!(out.len() < png.len());
        let back = image::load_from_memory(&out).unwrap().to_rgba8();
        assert!(psnr(back.as_raw(), img.to_rgba8().as_raw()) >= MIN_PALETTE_PSNR);
        let _ = lossless;
    }

    #[test]
    fn noisy_photo_png_refuses_visible_palette() {
        let img = DynamicImage::ImageRgb8(RgbImage::from_fn(256, 256, |x, y| {
            // three independent hashes, so the image has thousands of colours
            let h = |k: u32| ((x.wrapping_mul(2654435761) ^ y.wrapping_mul(40503) ^ k).wrapping_mul(2246822519) >> 24) as u8;
            Rgb([h(0x9e37), h(0x85eb), h(0xc2b2)])
        }));
        assert!(palette_png(&img).unwrap().is_none());
    }

    #[test]
    fn compress_writes_min_file_only_when_smaller() {
        let dir = tmp("e2e");
        let src = dir.join("photo.jpg");
        std::fs::write(&src, camera_jpeg()).unwrap();

        let out = compress(&src, Mode::Visual).unwrap();
        let path = PathBuf::from(out.output.clone().unwrap());
        assert_eq!(path.file_name().unwrap(), "photo_min.jpg");
        assert!(!out.lossless && out.size_bytes < out.original_bytes);

        // compressing the already-small result losslessly gains nothing
        let again = compress(&path, Mode::Lossless).unwrap();
        assert!(again.already_optimal && again.output.is_none());

        let bmp = dir.join("shot.bmp");
        DynamicImage::ImageRgb8(photo(200, 100)).save(&bmp).unwrap();
        let out = compress(&bmp, Mode::Lossless).unwrap();
        assert!(out.output.unwrap().ends_with("shot_min.png") && out.lossless);

        assert_eq!(compress(&dir.join("photo_min.jpg").with_extension("txt"), Mode::Lossless).is_err(), true);
        let _ = std::fs::remove_dir_all(&dir);
    }
}
