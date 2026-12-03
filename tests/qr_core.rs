use image::{DynamicImage, Rgba, RgbaImage, RgbImage};
use qr_logo::{build_qr, build_svg, export, export_sizes, rounded_mask, Format, Options, QrError};

const URL: &str = "https://example.com/forms/d/e/abc123/viewform?usp=header";

/// Decode ảnh QR bằng rqrr; panic nếu không đúng 1 QR đọc được.
fn decode(img: &RgbImage) -> String {
    let gray = DynamicImage::ImageRgb8(img.clone()).to_luma8();
    let mut prepared = rqrr::PreparedImage::prepare_from_greyscale(
        gray.width() as usize,
        gray.height() as usize,
        |x, y| gray.get_pixel(x as u32, y as u32).0[0],
    );
    let grids = prepared.detect_grids();
    assert_eq!(grids.len(), 1, "phải tìm thấy đúng 1 QR");
    let (_meta, content) = grids[0].decode().expect("QR phải decode được");
    content
}

fn solid_logo(color: [u8; 4]) -> DynamicImage {
    DynamicImage::ImageRgba8(RgbaImage::from_pixel(300, 300, Rgba(color)))
}

#[test]
fn qr_without_logo_decodes_to_input() {
    let img = build_qr(URL, None, &Options::default()).unwrap();
    assert_eq!(decode(&img), URL);
}

#[test]
fn qr_with_center_logo_still_decodes() {
    let logo = solid_logo([0, 150, 100, 255]);
    let img = build_qr(URL, Some(&logo), &Options::default()).unwrap();
    assert_eq!(decode(&img), URL);
    // Giữa ảnh phải là logo (xanh), không còn là module đen/trắng của QR.
    let c = img.get_pixel(img.width() / 2, img.height() / 2).0;
    assert!(c[1] > c[0] + 50, "pixel giữa phải mang màu logo, nhận {c:?}");
}

#[test]
fn oversized_logo_ratio_is_clamped() {
    let logo = solid_logo([200, 0, 0, 255]);
    let opts = Options { logo_ratio: 0.9, ..Options::default() };
    let img = build_qr(URL, Some(&logo), &opts).unwrap();
    assert_eq!(decode(&img), URL, "ratio quá lớn phải bị kẹp để QR vẫn quét được");
}

#[test]
fn transparent_logo_is_flattened_on_white() {
    let logo = solid_logo([0, 0, 0, 0]);
    let img = build_qr(URL, Some(&logo), &Options::default()).unwrap();
    let c = img.get_pixel(img.width() / 2, img.height() / 2).0;
    assert!(c.iter().all(|&v| v > 240), "logo trong suốt phải phủ nền trắng, nhận {c:?}");
}

#[test]
fn rounded_mask_makes_corners_transparent() {
    let m = rounded_mask(100, 20);
    assert_eq!(m.get_pixel(0, 0).0[0], 0, "góc phải trong suốt");
    assert_eq!(m.get_pixel(99, 99).0[0], 0, "góc đối diện phải trong suốt");
    assert_eq!(m.get_pixel(50, 50).0[0], 255, "tâm phải đặc");
    assert_eq!(m.get_pixel(50, 0).0[0], 255, "giữa cạnh trên phải đặc");
}

fn is_black(p: &image::Rgb<u8>) -> bool {
    p.0 == [0, 0, 0]
}

/// Mép vùng logo phải nằm trên ranh giới module: không ô module nào vừa có pixel đen vừa có pixel khác.
#[test]
fn logo_box_never_cuts_a_module_in_half() {
    let opts = Options::default();
    let logo = solid_logo([0, 150, 100, 255]);
    let img = build_qr(URL, Some(&logo), &opts).unwrap();
    let m = opts.module_px;
    for cy in 0..img.height() / m {
        for cx in 0..img.width() / m {
            let blacks = (0..m * m)
                .filter(|i| is_black(img.get_pixel(cx * m + i % m, cy * m + i / m)))
                .count() as u32;
            assert!(
                blacks == 0 || blacks == m * m,
                "module ({cx},{cy}) bị cắt dở: {blacks}/{} pixel đen",
                m * m
            );
        }
    }
}

/// Quanh logo phải có viền trắng dày ít nhất 1 module, như QR cũ.
#[test]
fn logo_has_one_module_white_margin() {
    let opts = Options::default();
    let logo = solid_logo([0, 150, 100, 255]);
    let img = build_qr(URL, Some(&logo), &opts).unwrap();

    // Bounding box của pixel mang màu logo (xanh rõ).
    let colored = |p: &image::Rgb<u8>| p.0[1] as i32 > p.0[0] as i32 + 50;
    let (mut x0, mut y0, mut x1, mut y1) = (u32::MAX, u32::MAX, 0, 0);
    for (x, y, p) in img.enumerate_pixels() {
        if colored(p) {
            (x0, y0, x1, y1) = (x0.min(x), y0.min(y), x1.max(x), y1.max(y));
        }
    }
    let m = opts.module_px;
    for y in y0 - m..=y1 + m {
        for x in x0 - m..=x1 + m {
            let inside = (x0..=x1).contains(&x) && (y0..=y1).contains(&y);
            if !inside {
                let p = img.get_pixel(x, y).0;
                assert!(p.iter().all(|&v| v > 240), "viền quanh logo tại ({x},{y}) không trắng: {p:?}");
            }
        }
    }
}

const NAVY: [u8; 3] = [30, 58, 120];

fn with_bg(bg: [u8; 3]) -> Options {
    Options { logo_bg: Some(bg), ..Options::default() }
}

/// Logo trong suốt + chọn nền màu: chỗ trống trong ô logo phải đúng màu đã chọn (không bị chỉnh tương phản).
#[test]
fn transparent_logo_gets_chosen_background() {
    let logo = solid_logo([0, 0, 0, 0]);
    let img = build_qr(URL, Some(&logo), &with_bg(NAVY)).unwrap();
    let c = img.get_pixel(img.width() / 2, img.height() / 2).0;
    assert_eq!(c, NAVY, "giữa ô logo phải đúng màu nền đã chọn");
}

/// Có nền màu thì logo thụt vào trong ô: sát mép ô là màu nền, giữa ô là logo.
#[test]
fn logo_is_inset_inside_background_tile() {
    let logo = solid_logo([220, 20, 20, 255]);
    let img = build_qr(URL, Some(&logo), &with_bg(NAVY)).unwrap();

    // Bounding box của ô logo: mọi pixel không trắng, không đen.
    let in_tile = |p: &image::Rgb<u8>| p.0 != [0, 0, 0] && p.0.iter().any(|&v| v < 200);
    let (mut x0, mut y0, mut x1) = (u32::MAX, u32::MAX, 0);
    for (x, y, p) in img.enumerate_pixels() {
        if in_tile(p) {
            (x0, y0, x1) = (x0.min(x), y0.min(y), x1.max(x));
        }
    }
    let mid = y0 + (x1 - x0) / 2;
    assert_eq!(img.get_pixel(x0 + 3, mid).0, NAVY, "sát mép trái ô phải là nền, không phải logo");
    let c = img.get_pixel(img.width() / 2, img.height() / 2).0;
    assert!(c[0] > 150 && c[2] < 100, "giữa ô phải là logo đỏ, nhận {c:?}");
}

/// SVG: PNG logo nhúng trong file cũng phải mang nền màu đã chọn.
#[test]
fn svg_logo_tile_uses_background_colour() {
    use base64::Engine as _;
    let logo = solid_logo([0, 0, 0, 0]);
    let svg = build_svg(URL, Some(&logo), &with_bg(NAVY)).unwrap();
    let b64 = svg.split("base64,").nth(1).unwrap().split('"').next().unwrap();
    let png = base64::engine::general_purpose::STANDARD.decode(b64).unwrap();
    let tile = image::load_from_memory(&png).unwrap().to_rgba8();
    let c = tile.get_pixel(tile.width() / 2, tile.height() / 2).0;
    assert_eq!(c, [NAVY[0], NAVY[1], NAVY[2], 255]);
}

#[test]
fn empty_input_returns_error() {
    assert!(matches!(build_qr("", None, &Options::default()), Err(QrError::Empty)));
    assert!(matches!(build_qr("   \n", None, &Options::default()), Err(QrError::Empty)));
}

#[test]
fn too_long_input_returns_error() {
    let long = "a".repeat(3000);
    assert!(matches!(build_qr(&long, None, &Options::default()), Err(QrError::TooLong)));
}

#[test]
fn export_sizes_have_exact_dimensions() {
    let img = build_qr(URL, None, &Options::default()).unwrap();
    let dir = std::env::temp_dir().join(format!("qr_logo_test_{}", std::process::id()));
    std::fs::create_dir_all(&dir).unwrap();

    let paths = export_sizes(&img, &dir).unwrap();
    let dims: Vec<(u32, u32)> =
        paths.iter().map(|p| image::image_dimensions(p).unwrap()).collect();

    assert_eq!(dims.len(), 4);
    assert_eq!(dims[0], (img.width(), img.height()));
    assert_eq!(&dims[1..], &[(400, 400), (800, 800), (1200, 1200)]);
    std::fs::remove_dir_all(&dir).ok();
}

/// Rebuilds the dark-module set from the `M x yh1v1h-1z` segments of an SVG path.
fn svg_dark_modules(svg: &str) -> std::collections::BTreeSet<(u32, u32)> {
    let mut set = std::collections::BTreeSet::new();
    for seg in svg.split('M').skip(1) {
        let Some(end) = seg.find("h1v1h-1z") else { continue };
        let mut nums = seg[..end].split_whitespace().map(|n| n.parse::<u32>().unwrap());
        set.insert((nums.next().unwrap(), nums.next().unwrap()));
    }
    set
}

fn temp_dir(tag: &str) -> std::path::PathBuf {
    let dir = std::env::temp_dir().join(format!("qr_logo_{tag}_{}", std::process::id()));
    std::fs::create_dir_all(&dir).unwrap();
    dir
}

#[test]
fn svg_is_wellformed_with_viewbox() {
    let svg = build_svg(URL, None, &Options::default()).unwrap();
    assert!(svg.starts_with("<svg"), "phải bắt đầu bằng <svg");
    assert!(svg.trim_end().ends_with("</svg>"));
    assert!(svg.contains("viewBox=\"0 0 "));
}

#[test]
fn svg_dark_modules_match_qr_matrix() {
    let svg = build_svg(URL, None, &Options::default()).unwrap();
    let border = Options::default().border;

    let code = qrcode::QrCode::with_error_correction_level(URL.as_bytes(), qrcode::EcLevel::H).unwrap();
    let w = code.width() as u32;
    let expected: std::collections::BTreeSet<(u32, u32)> = code
        .to_colors()
        .into_iter()
        .enumerate()
        .filter(|(_, c)| *c == qrcode::Color::Dark)
        .map(|(i, _)| (i as u32 % w + border, i as u32 / w + border))
        .collect();

    assert_eq!(svg_dark_modules(&svg), expected);
}

#[test]
fn svg_without_logo_has_no_image_tag() {
    let svg = build_svg(URL, None, &Options::default()).unwrap();
    assert!(!svg.contains("<image"));
}

#[test]
fn svg_with_logo_embeds_png_data_uri() {
    let logo = solid_logo([0, 150, 100, 255]);
    let svg = build_svg(URL, Some(&logo), &Options::default()).unwrap();
    assert!(svg.contains("<image"));
    assert!(svg.contains("data:image/png;base64,"));
}

/// Trong SVG (đơn vị = module), ô trắng sau logo phải có toạ độ và cạnh là số nguyên.
#[test]
fn svg_logo_box_is_aligned_to_module_grid() {
    let logo = solid_logo([0, 150, 100, 255]);
    let svg = build_svg(URL, Some(&logo), &Options::default()).unwrap();
    let rect = svg.split("<rect").nth(2).expect("phải có rect nền trắng cho logo");
    for attr in ["x", "y", "width", "height"] {
        let start = rect.find(&format!(" {attr}=\"")).unwrap() + attr.len() + 3;
        let v: f64 = rect[start..].split('"').next().unwrap().parse().unwrap();
        assert_eq!(v, v.round(), "{attr}={v} phải là số module nguyên");
    }
}

#[test]
fn svg_empty_input_returns_error() {
    assert!(matches!(build_svg(" ", None, &Options::default()), Err(QrError::Empty)));
}

#[test]
fn export_writes_only_selected_formats() {
    let dir = temp_dir("sel");
    let paths = export(URL, None, &Options::default(), &[Format::Png, Format::Svg], &dir).unwrap();
    let exts: Vec<_> = paths.iter().map(|p| p.extension().unwrap().to_str().unwrap().to_string()).collect();
    assert_eq!(exts.iter().filter(|e| *e == "png").count(), 4);
    assert_eq!(exts.iter().filter(|e| *e == "svg").count(), 1);
    assert_eq!(exts.iter().filter(|e| *e == "jpg").count(), 0);
    assert!(paths.iter().all(|p| p.exists()));
    std::fs::remove_dir_all(&dir).ok();
}

#[test]
fn export_jpg_has_exact_dimensions_and_decodes() {
    let dir = temp_dir("jpg");
    let paths = export(URL, None, &Options::default(), &[Format::Jpg], &dir).unwrap();
    assert_eq!(paths.len(), 4);
    let dims: Vec<_> = paths.iter().map(|p| image::image_dimensions(p).unwrap()).collect();
    assert_eq!(&dims[1..], &[(400, 400), (800, 800), (1200, 1200)]);
    let big = image::open(paths.last().unwrap()).unwrap().to_rgb8();
    assert_eq!(decode(&big), URL, "JPG nén vẫn phải quét được");
    std::fs::remove_dir_all(&dir).ok();
}

#[test]
fn export_without_formats_returns_error() {
    let dir = temp_dir("none");
    let r = export(URL, None, &Options::default(), &[], &dir);
    assert!(matches!(r, Err(QrError::NoFormat)));
    std::fs::remove_dir_all(&dir).ok();
}
