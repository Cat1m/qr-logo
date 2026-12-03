//! Generates the neutral demo logo: `cargo run --example make_sample_logo`.
use image::{Rgb, RgbImage};
use qr_logo::rounded_mask;

fn main() {
    let size = 256u32;
    let mask = rounded_mask(size, 48);
    let (cx, cy) = (size as f32 / 2.0, size as f32 / 2.0);
    let img = RgbImage::from_fn(size, size, |x, y| {
        let d = (x as f32 + 0.5 - cx).hypot(y as f32 + 0.5 - cy);
        let teal = [22.0, 140.0, 120.0];
        let white = [255.0, 255.0, 255.0];
        // White ring on a teal square; outside the rounded mask fades to white.
        let ring = if (60.0..84.0).contains(&d) { 1.0 } else { 0.0 };
        let a = mask.get_pixel(x, y)[0] as f32 / 255.0;
        let ch = |i: usize| {
            let c = teal[i] * (1.0 - ring) + white[i] * ring;
            (c * a + 255.0 * (1.0 - a)).round() as u8
        };
        Rgb([ch(0), ch(1), ch(2)])
    });
    std::fs::create_dir_all("assets").unwrap();
    img.save("assets/sample_logo.png").unwrap();
}
