use std::fmt;
use std::path::{Path, PathBuf};

use image::imageops::{self, FilterType};
use image::{DynamicImage, GrayImage, Luma, Rgb, RgbImage};
use qrcode::{Color, EcLevel, QrCode};

/// Max logo side / QR side. Error-correction level H recovers ~30% of codewords,
/// so a larger logo risks an unreadable code.
const MAX_LOGO_RATIO: f32 = 0.25;
const MIN_LOGO_RATIO: f32 = 0.05;
/// Output sizes (px) written next to the original-size image.
const EXPORT_SIZES: [u32; 3] = [400, 800, 1200];

/// Drawing options. `logo_ratio` is logo side / QR image side.
#[derive(Debug, Clone)]
pub struct Options {
    pub logo_ratio: f32,
    pub module_px: u32,
    pub border: u32,
}

impl Default for Options {
    fn default() -> Self {
        Self { logo_ratio: 1.0 / 6.0, module_px: 20, border: 4 }
    }
}

#[derive(Debug)]
pub enum QrError {
    Empty,
    TooLong,
    Io(String),
}

impl fmt::Display for QrError {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        match self {
            QrError::Empty => write!(f, "Chưa nhập nội dung"),
            QrError::TooLong => write!(f, "Nội dung quá dài để tạo QR mức sửa lỗi cao"),
            QrError::Io(msg) => write!(f, "Lỗi ghi file: {msg}"),
        }
    }
}

impl std::error::Error for QrError {}

/// Renders `data` as a QR image (error correction H) and stamps `logo` at the centre.
/// The logo is flattened onto white, so transparent PNGs never leave black holes.
pub fn build_qr(data: &str, logo: Option<&DynamicImage>, opts: &Options) -> Result<RgbImage, QrError> {
    if data.trim().is_empty() {
        return Err(QrError::Empty);
    }
    let code = QrCode::with_error_correction_level(data.as_bytes(), EcLevel::H)
        .map_err(|_| QrError::TooLong)?;

    let modules = code.width() as u32;
    let side = (modules + 2 * opts.border) * opts.module_px;
    let mut img = RgbImage::from_pixel(side, side, Rgb([255, 255, 255]));

    for (i, color) in code.to_colors().into_iter().enumerate() {
        if color == Color::Dark {
            let mx = (i as u32 % modules + opts.border) * opts.module_px;
            let my = (i as u32 / modules + opts.border) * opts.module_px;
            for y in my..my + opts.module_px {
                for x in mx..mx + opts.module_px {
                    img.put_pixel(x, y, Rgb([0, 0, 0]));
                }
            }
        }
    }

    if let Some(logo) = logo {
        stamp_logo(&mut img, logo, opts.logo_ratio);
    }
    Ok(img)
}

/// Anti-aliased rounded-square mask (255 inside, 0 outside, soft ~1px edge).
/// Uses the distance from each pixel centre to the nearest point of the inner `[r, size-r]` box.
pub fn rounded_mask(size: u32, radius: u32) -> GrayImage {
    let r = radius.min(size / 2) as f32;
    let max = size as f32 - r;
    GrayImage::from_fn(size, size, |x, y| {
        let (px, py) = (x as f32 + 0.5, y as f32 + 0.5);
        let d = (px - px.clamp(r, max)).hypot(py - py.clamp(r, max));
        Luma([((r - d + 0.5).clamp(0.0, 1.0) * 255.0).round() as u8])
    })
}

/// Writes the original image plus 400/800/1200 px versions into `dir`.
/// Returns the paths in that order.
pub fn export_sizes(img: &RgbImage, dir: &Path) -> Result<Vec<PathBuf>, QrError> {
    let save = |image: &RgbImage, name: String| -> Result<PathBuf, QrError> {
        let path = dir.join(name);
        image.save(&path).map_err(|e| QrError::Io(e.to_string()))?;
        Ok(path)
    };

    let mut paths = vec![save(img, "qr_original_size.png".into())?];
    for s in EXPORT_SIZES {
        let resized = imageops::resize(img, s, s, FilterType::Lanczos3);
        paths.push(save(&resized, format!("qr_{s}x{s}.png"))?);
    }
    Ok(paths)
}

/// Draws `logo` (rounded corners, white padding box) at the centre of `img`.
fn stamp_logo(img: &mut RgbImage, logo: &DynamicImage, ratio: f32) {
    let side = img.width();
    let logo_px = ((side as f32 * ratio.clamp(MIN_LOGO_RATIO, MAX_LOGO_RATIO)) as u32).max(8);
    let pad = (logo_px as f32 * 0.075).round() as u32;
    let box_px = logo_px + 2 * pad;

    // Keep aspect ratio, then centre on a white square so non-square logos aren't stretched.
    let fitted = logo.resize(logo_px, logo_px, FilterType::Lanczos3).to_rgba8();
    let mut tile = RgbImage::from_pixel(logo_px, logo_px, Rgb([255, 255, 255]));
    let (ox, oy) = ((logo_px - fitted.width()) / 2, (logo_px - fitted.height()) / 2);
    for (x, y, p) in fitted.enumerate_pixels() {
        let a = p[3] as f32 / 255.0;
        let blend = |c: u8| (c as f32 * a + 255.0 * (1.0 - a)).round() as u8;
        tile.put_pixel(ox + x, oy + y, Rgb([blend(p[0]), blend(p[1]), blend(p[2])]));
    }
    let mut tile = imageops::unsharpen(&tile, 1.0, 0);
    imageops::colorops::contrast_in_place(&mut tile, 20.0);

    let mask = rounded_mask(logo_px, logo_px / 10);
    let (bx, by) = ((side - box_px) / 2, (side - box_px) / 2);
    for y in 0..box_px {
        for x in 0..box_px {
            img.put_pixel(bx + x, by + y, Rgb([255, 255, 255]));
        }
    }
    for (x, y, p) in tile.enumerate_pixels() {
        let a = mask.get_pixel(x, y)[0] as f32 / 255.0;
        let blend = |c: u8| (c as f32 * a + 255.0 * (1.0 - a)).round() as u8;
        img.put_pixel(bx + pad + x, by + pad + y, Rgb([blend(p[0]), blend(p[1]), blend(p[2])]));
    }
}
