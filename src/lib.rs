use std::fmt::{self, Write as _};
use std::io::{BufWriter, Cursor};
use std::path::{Path, PathBuf};

use base64::Engine as _;
use base64::engine::general_purpose::STANDARD as BASE64;
use image::codecs::jpeg::JpegEncoder;
use image::imageops::{self, FilterType};
use image::{DynamicImage, GrayImage, ImageFormat, Luma, Rgb, RgbImage, Rgba, Rgba32FImage, RgbaImage};
use qrcode::{Color, EcLevel, QrCode};

/// Resolution range of the logo PNG embedded in SVG output: the source resolution, clamped so
/// small logos still look smooth and huge ones don't bloat the file.
const LOGO_SVG_MIN_PX: u32 = 400;
const LOGO_SVG_MAX_PX: u32 = 2000;
/// Max side of a print PNG; past this the RGBA buffer runs to hundreds of MB and SVG is the right file.
const MAX_PRINT_PX: u32 = 10_000;

/// Max logo side / QR side. Error-correction level H recovers ~30% of codewords,
/// so a larger logo risks an unreadable code.
const MAX_LOGO_RATIO: f32 = 0.25;
const MIN_LOGO_RATIO: f32 = 0.05;
/// Gap between the logo and each edge of its coloured tile, as a fraction of the tile side,
/// so the rounded corners never clip the artwork.
const LOGO_BG_INSET: f32 = 0.12;
/// Output sizes (px) written next to the original-size image.
const EXPORT_SIZES: [u32; 3] = [400, 800, 1200];

/// Drawing options. `logo_ratio` is logo side / QR image side.
/// `logo_bg` fills the rounded logo tile with a colour (logo inset inside it) instead of white.
/// `transparent` leaves the background and light modules see-through in PNG/SVG (JPG stays white).
#[derive(Debug, Clone)]
pub struct Options {
    pub logo_ratio: f32,
    pub module_px: u32,
    pub border: u32,
    pub logo_bg: Option<[u8; 3]>,
    pub transparent: bool,
}

impl Default for Options {
    fn default() -> Self {
        Self { logo_ratio: 1.0 / 6.0, module_px: 20, border: 4, logo_bg: None, transparent: false }
    }
}

#[derive(Debug)]
pub enum QrError {
    Empty,
    TooLong,
    NoFormat,
    TooLarge,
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
    let mut svg = format!("<svg xmlns=\"http://www.w3.org/2000/svg\" viewBox=\"0 0 {n} {n}\" width=\"{px}\" height=\"{px}\">");
    if !opts.transparent {
        write!(svg, "<rect width=\"{n}\" height=\"{n}\" fill=\"#fff\"/>").unwrap();
    }
    write!(svg, "<path fill=\"#000\" shape-rendering=\"crispEdges\" d=\"{path}\"/>").unwrap();

    if let Some(logo) = logo {
        let (box_pos, box_side) = logo_box(n, opts.logo_ratio);
        let side = box_side - 2;

        // Round the corners through alpha so the logo is one self-contained PNG.
        let tile_px = logo.width().max(logo.height()).clamp(LOGO_SVG_MIN_PX, LOGO_SVG_MAX_PX);
        let tile = prepare_tile(logo, tile_px, opts.logo_bg);
        let mask = rounded_mask(tile_px, tile_px / 10);
        let rgba = RgbaImage::from_fn(tile_px, tile_px, |x, y| {
            let p = tile.get_pixel(x, y);
            Rgba([p[0], p[1], p[2], mask.get_pixel(x, y)[0]])
        });
        let mut png = Vec::new();
        DynamicImage::ImageRgba8(rgba)
            .write_to(&mut Cursor::new(&mut png), ImageFormat::Png)
            .map_err(|e| QrError::Io(e.to_string()))?;

        if !opts.transparent {
            write!(svg, "<rect x=\"{box_pos}\" y=\"{box_pos}\" width=\"{box_side}\" height=\"{box_side}\" fill=\"#fff\"/>")
                .unwrap();
        }
        write!(
            svg,
            "<image x=\"{}\" y=\"{}\" width=\"{side}\" height=\"{side}\" href=\"data:image/png;base64,{}\"/>",
            box_pos + 1,
            box_pos + 1,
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
    let raster = build_qr_rgba(data, logo, opts)?;
    let mut paths = Vec::new();
    for &format in formats {
        match format {
            Format::Png | Format::Jpg => paths.extend(save_raster(&raster, dir, format, opts.transparent)?),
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
            QrError::TooLarge => write!(f, "Kích thước in quá lớn cho file ảnh, hãy dùng file SVG"),
            QrError::Io(msg) => write!(f, "Lỗi ghi file: {msg}"),
        }
    }
}

impl std::error::Error for QrError {}

/// Writes a print-ready PNG about `size_cm` wide at no less than `dpi`. It is drawn directly at that
/// size with a whole number of pixels per module (no resampling, so edges stay sharp) and tagged with
/// its DPI so print software opens it at the right physical size.
pub fn export_print(
    data: &str,
    logo: Option<&DynamicImage>,
    opts: &Options,
    size_cm: f32,
    dpi: u32,
    dir: &Path,
) -> Result<PathBuf, QrError> {
    let n = encode(data)?.width() as u32 + 2 * opts.border;
    let target = (size_cm / 2.54 * dpi as f32).round().max(1.0) as u32;
    let module_px = target.div_ceil(n);
    if module_px * n > MAX_PRINT_PX {
        return Err(QrError::TooLarge);
    }
    let img = build_qr_rgba(data, logo, &Options { module_px, ..opts.clone() })?;
    let img = if opts.transparent { DynamicImage::ImageRgba8(img) } else { DynamicImage::ImageRgb8(flatten(&img)) };

    let io = |e: &dyn fmt::Display| QrError::Io(e.to_string());
    let mut png = Vec::new();
    img.write_to(&mut Cursor::new(&mut png), ImageFormat::Png).map_err(|e| io(&e))?;
    let path = dir.join(format!("qr_print_{size_cm}cm_{dpi}dpi.png"));
    std::fs::write(&path, with_dpi(&png, dpi)).map_err(|e| io(&e))?;
    Ok(path)
}

/// Renders `data` as a QR image (error correction H) and stamps `logo` at the centre.
/// The logo is flattened onto white, so transparent PNGs never leave black holes.
pub fn build_qr(data: &str, logo: Option<&DynamicImage>, opts: &Options) -> Result<RgbImage, QrError> {
    Ok(flatten(&build_qr_rgba(data, logo, opts)?))
}

/// Same as `build_qr` with an alpha channel: with `opts.transparent` the background, light modules and
/// the margin round the logo are see-through, while dark modules and the logo tile stay opaque.
pub fn build_qr_rgba(data: &str, logo: Option<&DynamicImage>, opts: &Options) -> Result<RgbaImage, QrError> {
    let code = encode(data)?;

    let modules = code.width() as u32;
    let side = (modules + 2 * opts.border) * opts.module_px;
    let light = Rgba([255, 255, 255, if opts.transparent { 0 } else { 255 }]);
    let mut img = RgbaImage::from_pixel(side, side, light);

    for (i, color) in code.to_colors().into_iter().enumerate() {
        if color == Color::Dark {
            let mx = (i as u32 % modules + opts.border) * opts.module_px;
            let my = (i as u32 / modules + opts.border) * opts.module_px;
            for y in my..my + opts.module_px {
                for x in mx..mx + opts.module_px {
                    img.put_pixel(x, y, Rgba([0, 0, 0, 255]));
                }
            }
        }
    }

    if let Some(logo) = logo {
        stamp_logo(&mut img, logo, opts, light);
    }
    Ok(img)
}

/// Composites `img` onto white (what paper or a JPG shows).
fn flatten(img: &RgbaImage) -> RgbImage {
    RgbImage::from_fn(img.width(), img.height(), |x, y| {
        let p = img.get_pixel(x, y).0;
        let a = p[3] as f32 / 255.0;
        Rgb([0, 1, 2].map(|i| (p[i] as f32 * a + 255.0 * (1.0 - a)).round() as u8))
    })
}

/// Lanczos resize in premultiplied alpha, so the hidden colour of transparent pixels never
/// bleeds into neighbouring edges as a grey halo.
fn resize_rgba(img: &RgbaImage, side: u32) -> RgbaImage {
    let premul = Rgba32FImage::from_fn(img.width(), img.height(), |x, y| {
        let p = img.get_pixel(x, y).0.map(|v| v as f32 / 255.0);
        Rgba([p[0] * p[3], p[1] * p[3], p[2] * p[3], p[3]])
    });
    let resized = imageops::resize(&premul, side, side, FilterType::Lanczos3);
    RgbaImage::from_fn(side, side, |x, y| {
        let p = resized.get_pixel(x, y).0;
        let a = p[3].clamp(0.0, 1.0);
        if a <= 0.0 {
            return Rgba([0, 0, 0, 0]);
        }
        let c = |v: f32| ((v / a).clamp(0.0, 1.0) * 255.0).round() as u8;
        Rgba([c(p[0]), c(p[1]), c(p[2]), (a * 255.0).round() as u8])
    })
}

/// Inserts a `pHYs` chunk (pixels per metre) right after IHDR, which always ends at byte 33
/// (8-byte signature + 25-byte IHDR chunk). The `image` encoder offers no way to set it.
fn with_dpi(png: &[u8], dpi: u32) -> Vec<u8> {
    let ppm = (dpi as f32 / 0.0254).round() as u32;
    let mut chunk = b"pHYs".to_vec();
    chunk.extend(ppm.to_be_bytes());
    chunk.extend(ppm.to_be_bytes());
    chunk.push(1); // unit: metre
    let mut out = png[..33].to_vec();
    out.extend(9u32.to_be_bytes());
    out.extend(&chunk);
    out.extend(crc32(&chunk).to_be_bytes());
    out.extend(&png[33..]);
    out
}

/// CRC-32 (IEEE, reflected polynomial 0xEDB88320) as PNG chunks require; bitwise, as only a few bytes go through it.
fn crc32(bytes: &[u8]) -> u32 {
    let mut crc = !0u32;
    for &b in bytes {
        crc ^= b as u32;
        for _ in 0..8 {
            crc = if crc & 1 != 0 { (crc >> 1) ^ 0xEDB8_8320 } else { crc >> 1 };
        }
    }
    !crc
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
    save_raster(&DynamicImage::ImageRgb8(img.clone()).to_rgba8(), dir, Format::Png, false)
}

/// Same as `export_sizes` for PNG or JPG (JPG at quality 95). Alpha is kept only for PNG with
/// `keep_alpha`; everything else is flattened onto white.
fn save_raster(img: &RgbaImage, dir: &Path, format: Format, keep_alpha: bool) -> Result<Vec<PathBuf>, QrError> {
    let ext = if format == Format::Jpg { "jpg" } else { "png" };
    let save = |image: &RgbaImage, name: String| -> Result<PathBuf, QrError> {
        let path = dir.join(format!("{name}.{ext}"));
        let io = |e: &dyn fmt::Display| QrError::Io(e.to_string());
        if format == Format::Jpg {
            let file = std::fs::File::create(&path).map_err(|e| io(&e))?;
            JpegEncoder::new_with_quality(BufWriter::new(file), 95)
                .encode_image(&flatten(image))
                .map_err(|e| io(&e))?;
        } else if keep_alpha {
            image.save(&path).map_err(|e| io(&e))?;
        } else {
            flatten(image).save(&path).map_err(|e| io(&e))?;
        }
        Ok(path)
    };

    let mut paths = vec![save(img, "qr_original_size".into())?];
    for s in EXPORT_SIZES {
        paths.push(save(&resize_rgba(img, s), format!("qr_{s}x{s}"))?);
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

/// White area behind the logo, in whole modules of a QR `n` modules wide (quiet zone included):
/// returns (first module, side). The side is the logo plus a 1-module margin each way; both are odd,
/// and `n` always is, so the area is centred exactly and never cuts a module in half.
fn logo_box(n: u32, ratio: f32) -> (u32, u32) {
    let want = n as f32 * ratio.clamp(MIN_LOGO_RATIO, MAX_LOGO_RATIO);
    let logo = ((want - 1.0) / 2.0).round() as u32 * 2 + 1;
    let side = logo + 2;
    ((n - side) / 2, side)
}

/// Fits `logo` into a `px`×`px` square filled with `bg` (white if `None`; with a colour the logo is
/// inset by `LOGO_BG_INSET`), flattening transparency onto it. The logo is sharpened and
/// contrast-boosted to stay crisp, but fully transparent pixels are repainted so `bg` stays exact.
fn prepare_tile(logo: &DynamicImage, px: u32, bg: Option<[u8; 3]>) -> RgbImage {
    let fit = match bg {
        Some(_) => ((px as f32 * (1.0 - 2.0 * LOGO_BG_INSET)).round() as u32).max(1),
        None => px,
    };
    let bg = bg.unwrap_or([255, 255, 255]);
    let fitted = logo.resize(fit, fit, FilterType::Lanczos3).to_rgba8();
    let mut tile = RgbImage::from_pixel(px, px, Rgb(bg));
    let mut covered = GrayImage::new(px, px);
    let (ox, oy) = ((px - fitted.width()) / 2, (px - fitted.height()) / 2);
    for (x, y, p) in fitted.enumerate_pixels() {
        let a = p[3] as f32 / 255.0;
        let blend = |c: u8, b: u8| (c as f32 * a + b as f32 * (1.0 - a)).round() as u8;
        tile.put_pixel(ox + x, oy + y, Rgb([blend(p[0], bg[0]), blend(p[1], bg[1]), blend(p[2], bg[2])]));
        covered.put_pixel(ox + x, oy + y, Luma([p[3]]));
    }
    let mut tile = imageops::unsharpen(&tile, 1.0, 0);
    imageops::colorops::contrast_in_place(&mut tile, 20.0);
    for (x, y, p) in tile.enumerate_pixels_mut() {
        if covered.get_pixel(x, y)[0] == 0 {
            *p = Rgb(bg);
        }
    }
    tile
}

/// Draws `logo` (rounded corners) at the centre of `img`, on a `light` box snapped to the module grid.
/// The tile is composited "over" that box, so on a transparent box its rounded corners stay soft.
fn stamp_logo(img: &mut RgbaImage, logo: &DynamicImage, opts: &Options, light: Rgba<u8>) {
    let m = opts.module_px;
    let (start, side) = logo_box(img.width() / m, opts.logo_ratio);
    let (box_px, pad) = (side * m, m);
    let logo_px = box_px - 2 * pad;

    let tile = prepare_tile(logo, logo_px, opts.logo_bg);
    let mask = rounded_mask(logo_px, logo_px / 10);
    let (bx, by) = (start * m, start * m);
    for y in 0..box_px {
        for x in 0..box_px {
            img.put_pixel(bx + x, by + y, light);
        }
    }
    let under = light[3] as f32 / 255.0;
    for (x, y, p) in tile.enumerate_pixels() {
        let a = mask.get_pixel(x, y)[0] as f32 / 255.0;
        let out_a = a + under * (1.0 - a);
        let blend = |c: u8, b: u8| match out_a {
            0.0 => 0,
            _ => ((c as f32 * a + b as f32 * under * (1.0 - a)) / out_a).round() as u8,
        };
        let rgb = [0, 1, 2].map(|i| blend(p[i], light[i]));
        img.put_pixel(bx + pad + x, by + pad + y, Rgba([rgb[0], rgb[1], rgb[2], (out_a * 255.0).round() as u8]));
    }
}
