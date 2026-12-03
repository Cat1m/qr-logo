use std::fmt::{self, Write as _};
use std::io::{BufWriter, Cursor};
use std::path::{Path, PathBuf};

use base64::Engine as _;
use base64::engine::general_purpose::STANDARD as BASE64;
use image::codecs::jpeg::JpegEncoder;
use image::imageops::{self, FilterType};
use image::{DynamicImage, GrayImage, ImageFormat, Luma, Rgb, RgbImage};
use qrcode::{Color, EcLevel, QrCode};

/// Resolution of the logo PNG embedded in SVG output.
const LOGO_SVG_PX: u32 = 400;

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
    NoFormat,
    Io(String),
}

/// Output file format. PNG/JPG are written at 4 sizes, SVG as a single scalable file.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Format {
    Png,
    Jpg,
    Svg,
}

/// Builds an SVG: dark modules as one vector path, the logo as an embedded PNG image.
/// The viewBox is in module units (1 module = 1 unit) and the logo keeps the same relative
/// size/padding as the raster output.
pub fn build_svg(data: &str, logo: Option<&DynamicImage>, opts: &Options) -> Result<String, QrError> {
    let code = encode(data)?;
    let modules = code.width() as u32;
    let n = modules + 2 * opts.border;

    let mut path = String::new();
    for (i, color) in code.to_colors().into_iter().enumerate() {
        if color == Color::Dark {
            let (x, y) = (i as u32 % modules + opts.border, i as u32 / modules + opts.border);
            write!(path, "M{x} {y}h1v1h-1z").unwrap();
        }
    }

    let px = n * opts.module_px;
    let mut svg = format!(
        "<svg xmlns=\"http://www.w3.org/2000/svg\" viewBox=\"0 0 {n} {n}\" width=\"{px}\" height=\"{px}\">\
         <rect width=\"{n}\" height=\"{n}\" fill=\"#fff\"/>\
         <path fill=\"#000\" shape-rendering=\"crispEdges\" d=\"{path}\"/>"
    );

    if let Some(logo) = logo {
        let (side, pad) = logo_geometry(n as f32, opts.logo_ratio);
        let box_side = side + 2.0 * pad;
        let box_pos = (n as f32 - box_side) / 2.0;

        // Round the corners through alpha so the logo is one self-contained PNG.
        let tile = prepare_tile(logo, LOGO_SVG_PX);
        let mask = rounded_mask(LOGO_SVG_PX, LOGO_SVG_PX / 10);
        let rgba = image::RgbaImage::from_fn(LOGO_SVG_PX, LOGO_SVG_PX, |x, y| {
            let p = tile.get_pixel(x, y);
            image::Rgba([p[0], p[1], p[2], mask.get_pixel(x, y)[0]])
        });
        let mut png = Vec::new();
        DynamicImage::ImageRgba8(rgba)
            .write_to(&mut Cursor::new(&mut png), ImageFormat::Png)
            .map_err(|e| QrError::Io(e.to_string()))?;

        write!(
            svg,
            "<rect x=\"{box_pos:.3}\" y=\"{box_pos:.3}\" width=\"{box_side:.3}\" height=\"{box_side:.3}\" fill=\"#fff\"/>\
             <image x=\"{:.3}\" y=\"{:.3}\" width=\"{side:.3}\" height=\"{side:.3}\" href=\"data:image/png;base64,{}\"/>",
            box_pos + pad,
            box_pos + pad,
            BASE64.encode(&png)
        )
        .unwrap();
    }
    svg.push_str("</svg>");
    Ok(svg)
}

/// Writes every selected format of the QR for `data` into `dir`; returns the written paths.
pub fn export(
    data: &str,
    logo: Option<&DynamicImage>,
    opts: &Options,
    formats: &[Format],
    dir: &Path,
) -> Result<Vec<PathBuf>, QrError> {
    if formats.is_empty() {
        return Err(QrError::NoFormat);
    }
    let raster = build_qr(data, logo, opts)?;
    let mut paths = Vec::new();
    for &format in formats {
        match format {
            Format::Png | Format::Jpg => paths.extend(save_raster(&raster, dir, format)?),
            Format::Svg => {
                let path = dir.join("qr.svg");
                std::fs::write(&path, build_svg(data, logo, opts)?).map_err(|e| QrError::Io(e.to_string()))?;
                paths.push(path);
            }
        }
    }
    Ok(paths)
}

impl fmt::Display for QrError {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        match self {
            QrError::Empty => write!(f, "Chưa nhập nội dung"),
            QrError::TooLong => write!(f, "Nội dung quá dài để tạo QR mức sửa lỗi cao"),
            QrError::NoFormat => write!(f, "Chưa chọn định dạng nào để lưu"),
            QrError::Io(msg) => write!(f, "Lỗi ghi file: {msg}"),
        }
    }
}

impl std::error::Error for QrError {}

/// Renders `data` as a QR image (error correction H) and stamps `logo` at the centre.
/// The logo is flattened onto white, so transparent PNGs never leave black holes.
pub fn build_qr(data: &str, logo: Option<&DynamicImage>, opts: &Options) -> Result<RgbImage, QrError> {
    let code = encode(data)?;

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
    save_raster(img, dir, Format::Png)
}

/// Same as `export_sizes` for PNG or JPG (JPG at quality 95).
fn save_raster(img: &RgbImage, dir: &Path, format: Format) -> Result<Vec<PathBuf>, QrError> {
    let ext = if format == Format::Jpg { "jpg" } else { "png" };
    let save = |image: &RgbImage, name: String| -> Result<PathBuf, QrError> {
        let path = dir.join(format!("{name}.{ext}"));
        let io = |e: &dyn fmt::Display| QrError::Io(e.to_string());
        if format == Format::Jpg {
            let file = std::fs::File::create(&path).map_err(|e| io(&e))?;
            JpegEncoder::new_with_quality(BufWriter::new(file), 95)
                .encode_image(image)
                .map_err(|e| io(&e))?;
        } else {
            image.save(&path).map_err(|e| io(&e))?;
        }
        Ok(path)
    };

    let mut paths = vec![save(img, "qr_original_size".into())?];
    for s in EXPORT_SIZES {
        let resized = imageops::resize(img, s, s, FilterType::Lanczos3);
        paths.push(save(&resized, format!("qr_{s}x{s}"))?);
    }
    Ok(paths)
}

/// Encodes `data` at error-correction level H.
fn encode(data: &str) -> Result<QrCode, QrError> {
    if data.trim().is_empty() {
        return Err(QrError::Empty);
    }
    QrCode::with_error_correction_level(data.as_bytes(), EcLevel::H).map_err(|_| QrError::TooLong)
}

/// Logo side and padding for a QR of `side` (any unit), with the ratio clamped to a scannable range.
fn logo_geometry(side: f32, ratio: f32) -> (f32, f32) {
    let logo = side * ratio.clamp(MIN_LOGO_RATIO, MAX_LOGO_RATIO);
    (logo, logo * 0.075)
}

/// Fits `logo` into a `px`×`px` white square (aspect kept, transparency flattened onto white),
/// then sharpens and boosts contrast slightly so it stays crisp inside the QR.
fn prepare_tile(logo: &DynamicImage, px: u32) -> RgbImage {
    let fitted = logo.resize(px, px, FilterType::Lanczos3).to_rgba8();
    let mut tile = RgbImage::from_pixel(px, px, Rgb([255, 255, 255]));
    let (ox, oy) = ((px - fitted.width()) / 2, (px - fitted.height()) / 2);
    for (x, y, p) in fitted.enumerate_pixels() {
        let a = p[3] as f32 / 255.0;
        let blend = |c: u8| (c as f32 * a + 255.0 * (1.0 - a)).round() as u8;
        tile.put_pixel(ox + x, oy + y, Rgb([blend(p[0]), blend(p[1]), blend(p[2])]));
    }
    let mut tile = imageops::unsharpen(&tile, 1.0, 0);
    imageops::colorops::contrast_in_place(&mut tile, 20.0);
    tile
}

/// Draws `logo` (rounded corners, white padding box) at the centre of `img`.
fn stamp_logo(img: &mut RgbImage, logo: &DynamicImage, ratio: f32) {
    let side = img.width();
    let (logo_f, pad_f) = logo_geometry(side as f32, ratio);
    let logo_px = (logo_f as u32).max(8);
    let pad = pad_f.round() as u32;
    let box_px = logo_px + 2 * pad;

    let tile = prepare_tile(logo, logo_px);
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
