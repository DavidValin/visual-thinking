//! Generates assets/icon.png (the app logo / window icon).
//!   cargo run --example gen_icon
use tiny_skia::*;

fn main() {
    let size = 512.0;
    let mut pm = Pixmap::new(size as u32, size as u32).unwrap();

    // Rounded indigo tile.
    let mut bg = Paint::default();
    bg.set_color_rgba8(79, 70, 229, 255);
    bg.anti_alias = true;
    let r = 96.0;
    let mut pb = PathBuilder::new();
    pb.move_to(r, 0.0);
    pb.line_to(size - r, 0.0);
    pb.quad_to(size, 0.0, size, r);
    pb.line_to(size, size - r);
    pb.quad_to(size, size, size - r, size);
    pb.line_to(r, size);
    pb.quad_to(0.0, size, 0.0, size - r);
    pb.line_to(0.0, r);
    pb.quad_to(0.0, 0.0, r, 0.0);
    pb.close();
    pm.fill_path(
        &pb.finish().unwrap(),
        &bg,
        FillRule::Winding,
        Transform::identity(),
        None,
    );

    // Yellow highlighter bar.
    let mut hl = Paint::default();
    hl.set_color_rgba8(255, 225, 0, 200);
    hl.anti_alias = true;
    let bar = Rect::from_ltrb(96.0, 300.0, 416.0, 372.0).unwrap();
    pm.fill_rect(bar, &hl, Transform::identity(), None);

    // White "thought" stroke: a smooth loop with an arrow head.
    let mut ink = Paint::default();
    ink.set_color_rgba8(255, 255, 255, 255);
    ink.anti_alias = true;
    let mut pb = PathBuilder::new();
    pb.move_to(96.0, 336.0);
    pb.cubic_to(140.0, 120.0, 260.0, 100.0, 256.0, 200.0);
    pb.cubic_to(252.0, 290.0, 150.0, 260.0, 200.0, 180.0);
    pb.cubic_to(250.0, 100.0, 380.0, 160.0, 400.0, 336.0);
    let path = pb.finish().unwrap();
    let stroke = Stroke {
        width: 34.0,
        line_cap: LineCap::Round,
        line_join: LineJoin::Round,
        ..Default::default()
    };
    pm.stroke_path(&path, &ink, &stroke, Transform::identity(), None);

    // Arrow head at the end of the stroke, pointing down.
    let mut pb = PathBuilder::new();
    pb.move_to(400.0, 420.0);
    pb.line_to(340.0, 330.0);
    pb.line_to(460.0, 330.0);
    pb.close();
    pm.fill_path(
        &pb.finish().unwrap(),
        &ink,
        FillRule::Winding,
        Transform::identity(),
        None,
    );

    std::fs::create_dir_all("assets").unwrap();
    pm.save_png("assets/icon.png").unwrap();
    println!("wrote assets/icon.png");
}
