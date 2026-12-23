//! Debug helper: crop a region of a PNG and scale it up (nearest neighbour).
//!   cargo run --example crop -- in.png out.png x y w h scale
use tiny_skia::*;
fn main() {
    let a: Vec<String> = std::env::args().collect();
    let src = Pixmap::load_png(&a[1]).unwrap();
    let (x, y, w, h, s): (f32, f32, u32, u32, f32) = (
        a[3].parse().unwrap(),
        a[4].parse().unwrap(),
        a[5].parse().unwrap(),
        a[6].parse().unwrap(),
        a[7].parse().unwrap(),
    );
    let mut out = Pixmap::new((w as f32 * s) as u32, (h as f32 * s) as u32).unwrap();
    let paint = PixmapPaint {
        quality: FilterQuality::Nearest,
        ..Default::default()
    };
    out.draw_pixmap(
        0,
        0,
        src.as_ref(),
        &paint,
        Transform::from_scale(s, s).pre_translate(-x, -y),
        None,
    );
    out.save_png(&a[2]).unwrap();
}
