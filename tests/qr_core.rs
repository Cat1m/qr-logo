use image::{DynamicImage, Rgba, RgbaImage, RgbImage};
use qr_logo::{
    build_qr, build_qr_rgba, build_svg, export, export_print, export_sizes, rounded_mask, Format, Options, QrError,
};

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

fn transparent() -> Options {
    Options { transparent: true, ..Options::default() }
}

/// Trộn ảnh RGBA lên nền trắng, như khi in lên giấy trắng.
fn flatten_on_white(img: &RgbaImage) -> RgbImage {
    RgbImage::from_fn(img.width(), img.height(), |x, y| {
        let p = img.get_pixel(x, y).0;
        let a = p[3] as f32 / 255.0;
        image::Rgb([0, 1, 2].map(|i| (p[i] as f32 * a + 255.0 * (1.0 - a)).round() as u8))
    })
}

/// Giải mã PNG logo nhúng trong SVG.
fn embedded_logo(svg: &str) -> RgbaImage {
    use base64::Engine as _;
    let b64 = svg.split("base64,").nth(1).unwrap().split('"').next().unwrap();
    let png = base64::engine::general_purpose::STANDARD.decode(b64).unwrap();
    image::load_from_memory(&png).unwrap().to_rgba8()
}

/// Nền trong suốt: viền ngoài trong suốt, module đen vẫn đục; trộn lên giấy trắng vẫn quét được.
#[test]
fn transparent_render_clears_background_keeps_dark_modules() {
    let img = build_qr_rgba(URL, None, &transparent()).unwrap();
    assert_eq!(img.get_pixel(0, 0).0[3], 0, "viền ngoài phải trong suốt");
    // Góc trên-trái finder pattern luôn là module đen, ngay sau quiet zone.
    let b = Options::default().border * Options::default().module_px;
    assert_eq!(img.get_pixel(b + 1, b + 1).0, [0, 0, 0, 255], "module đen phải đục");
    assert_eq!(decode(&flatten_on_white(&img)), URL);
}

/// Không bật trong suốt: ảnh RGBA đục hoàn toàn và trùng khớp với build_qr.
#[test]
fn opaque_render_matches_build_qr() {
    let logo = solid_logo([0, 150, 100, 255]);
    let rgba = build_qr_rgba(URL, Some(&logo), &Options::default()).unwrap();
    assert!(rgba.pixels().all(|p| p.0[3] == 255), "mặc định phải đục hoàn toàn");
    assert_eq!(flatten_on_white(&rgba), build_qr(URL, Some(&logo), &Options::default()).unwrap());
}

/// Trong suốt nhưng ô logo vẫn đục (giữ nền màu), còn viền 1 module quanh ô thì trong suốt.
#[test]
fn transparent_keeps_logo_tile_opaque() {
    let opts = Options { transparent: true, logo_bg: Some(NAVY), ..Options::default() };
    let img = build_qr_rgba(URL, Some(&solid_logo([0, 0, 0, 0])), &opts).unwrap();
    let c = img.width() / 2;
    assert_eq!(img.get_pixel(c, c).0, [NAVY[0], NAVY[1], NAVY[2], 255], "ô logo phải đục, đúng màu nền");
    // Đi từ tâm sang trái tới mép ô logo; ngay ngoài mép là viền quanh ô.
    let mut x = c;
    while img.get_pixel(x, c).0[3] == 255 {
        x -= 1;
    }
    assert_eq!(img.get_pixel(x - 2, c).0[3], 0, "viền quanh ô logo phải trong suốt");
}

/// PNG trong suốt giữ alpha ở mọi kích thước; JPG không có alpha nên vẫn nền trắng.
#[test]
fn export_transparent_png_keeps_alpha_jpg_stays_white() {
    let dir = temp_dir("transp");
    let paths = export(URL, None, &transparent(), &[Format::Png, Format::Jpg], &dir).unwrap();
    for p in &paths {
        let c = image::open(p).unwrap().to_rgba8().get_pixel(0, 0).0;
        if p.extension().unwrap() == "png" {
            assert_eq!(c[3], 0, "{p:?}: góc phải trong suốt");
        } else {
            assert!(c[..3].iter().all(|&v| v > 240) && c[3] == 255, "{p:?}: góc phải trắng, nhận {c:?}");
        }
    }
    std::fs::remove_dir_all(&dir).ok();
}

/// Thu nhỏ ảnh trong suốt phải dùng premultiplied alpha: màu ẩn của pixel trong suốt không được
/// lem vào mép module đen (thành quầng xám) hay mép ô logo trắng. Mọi pixel đủ đục phải đen hoặc trắng.
#[test]
fn downscaled_transparent_png_has_no_grey_halo() {
    let dir = temp_dir("halo");
    let logo = solid_logo([255, 255, 255, 255]);
    let paths = export(URL, Some(&logo), &transparent(), &[Format::Png], &dir).unwrap();
    let small = image::open(&paths[1]).unwrap().to_rgba8(); // bản 400×400
    for (x, y, p) in small.enumerate_pixels() {
        if p[3] >= 32 {
            let v = p[0];
            assert!(v <= 40 || v >= 215, "quầng xám tại ({x},{y}): {:?}", p.0);
        }
    }
    std::fs::remove_dir_all(&dir).ok();
}

#[test]
fn svg_transparent_has_no_white_background() {
    let svg = build_svg(URL, Some(&solid_logo([0, 150, 100, 255])), &transparent()).unwrap();
    assert!(!svg.contains("#fff"), "SVG trong suốt không được có hình nền trắng");
    assert!(svg.contains("<image"), "logo vẫn phải có");
}

/// Logo trong SVG dùng độ phân giải gốc, kẹp trong [400, 2000] px, để in khổ lớn không bị rỗ.
#[test]
fn svg_logo_resolution_follows_source_within_limits() {
    for ((w, h), expected) in [((1600, 1600), 1600), ((3000, 100), 2000), ((100, 100), 400)] {
        let logo = DynamicImage::ImageRgba8(RgbaImage::from_pixel(w, h, Rgba([0, 150, 100, 255])));
        let svg = build_svg(URL, Some(&logo), &Options::default()).unwrap();
        assert_eq!(embedded_logo(&svg).width(), expected, "logo {w}x{h}");
    }
}

/// Xuất in 30cm @300dpi: vẽ thẳng với số pixel/module nguyên, cạnh ≥ 3543px, ghi pHYs 11811 px/m.
#[test]
fn print_export_renders_whole_modules_at_requested_dpi() {
    let dir = temp_dir("print");
    let logo = solid_logo([0, 150, 100, 255]);
    let path = export_print(URL, Some(&logo), &Options::default(), 30.0, 300, &dir).unwrap();
    let img = image::open(&path).unwrap().to_rgb8();

    let code = qrcode::QrCode::with_error_correction_level(URL.as_bytes(), qrcode::EcLevel::H).unwrap();
    let n = code.width() as u32 + 2 * Options::default().border;
    let target = (30.0f32 / 2.54 * 300.0).round() as u32;
    assert_eq!(img.width() % n, 0, "mỗi module phải là số pixel nguyên");
    assert!(img.width() >= target && img.width() < target + n, "cạnh {} px, cần ≥ {target}", img.width());

    let bytes = std::fs::read(&path).unwrap();
    let i = bytes.windows(4).position(|w| w == b"pHYs").expect("phải có chunk pHYs");
    assert_eq!(u32::from_be_bytes(bytes[i + 4..i + 8].try_into().unwrap()), 11811, "300 dpi = 11811 px/m");
    assert_eq!(bytes[i + 12], 1, "đơn vị pHYs phải là mét");
    assert_eq!(decode(&img), URL);
    std::fs::remove_dir_all(&dir).ok();
}

#[test]
fn print_export_respects_transparent() {
    let dir = temp_dir("print_t");
    let path = export_print(URL, None, &transparent(), 5.0, 150, &dir).unwrap();
    assert_eq!(image::open(&path).unwrap().to_rgba8().get_pixel(0, 0).0[3], 0);
    std::fs::remove_dir_all(&dir).ok();
}

/// 2m @300dpi ≈ 23622px, quá nặng cho file ảnh: phải báo lỗi để người dùng chuyển sang SVG.
#[test]
fn print_export_rejects_huge_sizes() {
    let dir = temp_dir("huge");
    let r = export_print(URL, None, &Options::default(), 200.0, 300, &dir);
    assert!(matches!(r, Err(QrError::TooLarge)));
    std::fs::remove_dir_all(&dir).ok();
}
