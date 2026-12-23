//! PNG (via tiny-skia) and PDF (hand-written, no dependencies) export.

use crate::model::{shapes_bbox, Cap, Color, Shape, Style, P};
use crate::render::{ellipse_beziers, render_shapes, Cubic, Dash, Renderer};
use std::collections::BTreeMap;
use std::fmt::Write as _;

/// Margin, in world units, added around the drawing when exporting.
pub const EXPORT_MARGIN: f32 = 24.0;

// ---------------------------------------------------------------- PNG ------

struct SkiaRenderer {
    pixmap: tiny_skia::Pixmap,
    /// World -> pixel: pixel = (world - offset) * scale
    offset: P,
    scale: f32,
}

impl SkiaRenderer {
    fn pt(&self, p: P) -> (f32, f32) {
        (
            (p.x - self.offset.x) * self.scale,
            (p.y - self.offset.y) * self.scale,
        )
    }
    fn paint(&self, c: Color) -> tiny_skia::Paint<'static> {
        let mut paint = tiny_skia::Paint::default();
        paint.set_color_rgba8(c.r, c.g, c.b, c.a);
        paint.anti_alias = true;
        paint
    }
    fn stroke(&self, st: &Style, dash: Dash) -> tiny_skia::Stroke {
        tiny_skia::Stroke {
            width: (st.width * self.scale).max(0.5),
            line_cap: match st.cap {
                Cap::Round => tiny_skia::LineCap::Round,
                Cap::Butt => tiny_skia::LineCap::Butt,
            },
            line_join: tiny_skia::LineJoin::Round,
            dash: dash.and_then(|(d, g)| {
                tiny_skia::StrokeDash::new(vec![d * self.scale, g * self.scale], 0.0)
            }),
            ..Default::default()
        }
    }
    fn path_from(&self, pts: &[P], closed: bool) -> Option<tiny_skia::Path> {
        let mut pb = tiny_skia::PathBuilder::new();
        for (i, p) in pts.iter().enumerate() {
            let (x, y) = self.pt(*p);
            if i == 0 {
                pb.move_to(x, y);
            } else {
                pb.line_to(x, y);
            }
        }
        if closed {
            pb.close();
        }
        pb.finish()
    }
    fn stroke_path(&mut self, path: &tiny_skia::Path, st: &Style, dash: Dash) {
        let paint = self.paint(st.color);
        let stroke = self.stroke(st, dash);
        self.pixmap.stroke_path(
            path,
            &paint,
            &stroke,
            tiny_skia::Transform::identity(),
            None,
        );
    }
    fn fill_path(&mut self, path: &tiny_skia::Path, c: Color) {
        let paint = self.paint(c);
        self.pixmap.fill_path(
            path,
            &paint,
            tiny_skia::FillRule::Winding,
            tiny_skia::Transform::identity(),
            None,
        );
    }
}

impl Renderer for SkiaRenderer {
    fn curve(&mut self, start: P, segs: &[Cubic], style: &Style) {
        let mut pb = tiny_skia::PathBuilder::new();
        let (x, y) = self.pt(start);
        pb.move_to(x, y);
        for &(c1, c2, p) in segs {
            let (x1, y1) = self.pt(c1);
            let (x2, y2) = self.pt(c2);
            let (x3, y3) = self.pt(p);
            pb.cubic_to(x1, y1, x2, y2, x3, y3);
        }
        if let Some(path) = pb.finish() {
            self.stroke_path(&path, style, None);
        }
    }

    fn polyline(&mut self, pts: &[P], style: &Style, dash: Dash, closed: bool) {
        if pts.len() == 1 {
            let (x, y) = self.pt(pts[0]);
            if let Some(path) =
                tiny_skia::PathBuilder::from_circle(x, y, (style.width * self.scale * 0.5).max(0.5))
            {
                self.fill_path(&path, style.color);
            }
            return;
        }
        if let Some(path) = self.path_from(pts, closed) {
            self.stroke_path(&path, style, dash);
        }
    }

    fn polygon_fill(&mut self, pts: &[P], color: Color) {
        if let Some(path) = self.path_from(pts, true) {
            self.fill_path(&path, color);
        }
    }

    fn ellipse(&mut self, min: P, max: P, style: &Style) {
        let (x0, y0) = self.pt(min);
        let (x1, y1) = self.pt(max);
        let Some(rect) = tiny_skia::Rect::from_ltrb(x0.min(x1), y0.min(y1), x0.max(x1), y0.max(y1))
        else {
            return;
        };
        let Some(path) = tiny_skia::PathBuilder::from_oval(rect) else {
            return;
        };
        if let Some(f) = style.fill {
            self.fill_path(&path, f);
        }
        self.stroke_path(&path, style, None);
    }

    fn rect(&mut self, min: P, max: P, style: &Style) {
        let (x0, y0) = self.pt(min);
        let (x1, y1) = self.pt(max);
        let Some(rect) = tiny_skia::Rect::from_ltrb(x0.min(x1), y0.min(y1), x0.max(x1), y0.max(y1))
        else {
            return;
        };
        let path = tiny_skia::PathBuilder::from_rect(rect);
        if let Some(f) = style.fill {
            self.fill_path(&path, f);
        }
        self.stroke_path(&path, style, None);
    }
}

/// Rasterise `shapes` to PNG bytes. `scale` is pixels per world unit.
pub fn render_png(
    shapes: &[Shape],
    scale: f32,
    background: Option<Color>,
) -> Result<Vec<u8>, String> {
    let bbox = shapes_bbox(shapes)
        .ok_or("nothing to export")?
        .expand(EXPORT_MARGIN);
    let w = (bbox.width() * scale).ceil().max(1.0) as u32;
    let h = (bbox.height() * scale).ceil().max(1.0) as u32;
    if w > 16384 || h > 16384 {
        return Err(format!("image too large ({w}x{h}); lower the export scale"));
    }
    let mut pixmap = tiny_skia::Pixmap::new(w, h).ok_or("could not allocate image")?;
    if let Some(bg) = background {
        pixmap.fill(tiny_skia::Color::from_rgba8(bg.r, bg.g, bg.b, bg.a));
    }
    let mut r = SkiaRenderer {
        pixmap,
        offset: bbox.min,
        scale,
    };
    render_shapes(&mut r, shapes);
    r.pixmap.encode_png().map_err(|e| e.to_string())
}

// ---------------------------------------------------------------- PDF ------

struct PdfRenderer {
    content: String,
    /// World -> page: x' = (x - offset.x) * scale; y' = height - (y - offset.y) * scale
    offset: P,
    scale: f32,
    height: f32,
    /// alpha (0-255) -> graphics state name index
    alphas: BTreeMap<u8, usize>,
    current_alpha: Option<u8>,
}

fn f(v: f32) -> String {
    let s = format!("{:.3}", v);
    let s = s.trim_end_matches('0').trim_end_matches('.').to_string();
    if s.is_empty() || s == "-0" {
        "0".into()
    } else {
        s
    }
}

impl PdfRenderer {
    fn pt(&self, p: P) -> (f32, f32) {
        (
            (p.x - self.offset.x) * self.scale,
            self.height - (p.y - self.offset.y) * self.scale,
        )
    }
    fn set_alpha(&mut self, a: u8) {
        if self.current_alpha == Some(a) {
            return;
        }
        let n = self.alphas.len();
        let idx = *self.alphas.entry(a).or_insert(n);
        let _ = writeln!(self.content, "/GS{idx} gs");
        self.current_alpha = Some(a);
    }
    fn set_stroke(&mut self, st: &Style, dash: Dash) {
        let c = st.color;
        let _ = writeln!(
            self.content,
            "{} {} {} RG {} w {} J 1 j",
            f(c.r as f32 / 255.0),
            f(c.g as f32 / 255.0),
            f(c.b as f32 / 255.0),
            f((st.width * self.scale).max(0.25)),
            match st.cap {
                Cap::Round => 1,
                Cap::Butt => 0,
            }
        );
        match dash {
            Some((d, g)) => {
                let _ = writeln!(
                    self.content,
                    "[{} {}] 0 d",
                    f(d * self.scale),
                    f(g * self.scale)
                );
            }
            None => self.content.push_str("[] 0 d\n"),
        }
    }
    fn set_fill(&mut self, c: Color) {
        let _ = writeln!(
            self.content,
            "{} {} {} rg",
            f(c.r as f32 / 255.0),
            f(c.g as f32 / 255.0),
            f(c.b as f32 / 255.0)
        );
    }
    fn path(&mut self, pts: &[P], closed: bool) {
        for (i, p) in pts.iter().enumerate() {
            let (x, y) = self.pt(*p);
            let _ = writeln!(
                self.content,
                "{} {} {}",
                f(x),
                f(y),
                if i == 0 { "m" } else { "l" }
            );
        }
        if closed {
            self.content.push_str("h\n");
        }
    }
    fn ellipse_path(&self, min: P, max: P) -> String {
        let (start, segs) = ellipse_beziers(min, max);
        let (sx, sy) = self.pt(start);
        let mut s = format!("{} {} m\n", f(sx), f(sy));
        for (c1, c2, e) in segs {
            let (x1, y1) = self.pt(c1);
            let (x2, y2) = self.pt(c2);
            let (x3, y3) = self.pt(e);
            let _ = writeln!(
                s,
                "{} {} {} {} {} {} c",
                f(x1),
                f(y1),
                f(x2),
                f(y2),
                f(x3),
                f(y3)
            );
        }
        s.push_str("h\n");
        s
    }
    /// Paint a closed path (already serialised as PDF operators) with the style's fill + stroke.
    fn emit_closed(&mut self, path: &str, st: &Style) {
        match st.fill {
            Some(fc) if fc.a == st.color.a => {
                self.set_fill(fc);
                self.set_stroke(st, None);
                self.set_alpha(st.color.a);
                self.content.push_str(path);
                self.content.push_str("B\n");
            }
            Some(fc) => {
                // Different alphas for fill and stroke: paint them as separate operations.
                self.set_fill(fc);
                self.set_alpha(fc.a);
                self.content.push_str(path);
                self.content.push_str("f\n");
                self.set_stroke(st, None);
                self.set_alpha(st.color.a);
                self.content.push_str(path);
                self.content.push_str("S\n");
            }
            None => {
                self.set_stroke(st, None);
                self.set_alpha(st.color.a);
                self.content.push_str(path);
                self.content.push_str("S\n");
            }
        }
    }
}

impl Renderer for PdfRenderer {
    fn curve(&mut self, start: P, segs: &[Cubic], style: &Style) {
        self.set_stroke(style, None);
        self.set_alpha(style.color.a);
        let (sx, sy) = self.pt(start);
        let _ = writeln!(self.content, "{} {} m", f(sx), f(sy));
        for &(c1, c2, p) in segs {
            let (x1, y1) = self.pt(c1);
            let (x2, y2) = self.pt(c2);
            let (x3, y3) = self.pt(p);
            let _ = writeln!(
                self.content,
                "{} {} {} {} {} {} c",
                f(x1),
                f(y1),
                f(x2),
                f(y2),
                f(x3),
                f(y3)
            );
        }
        self.content.push_str("S\n");
    }

    fn polyline(&mut self, pts: &[P], style: &Style, dash: Dash, closed: bool) {
        if pts.is_empty() {
            return;
        }
        self.set_stroke(style, dash);
        self.set_alpha(style.color.a);
        if pts.len() == 1 {
            // A dot: zero-length segment with round caps renders as a circle.
            self.path(&[pts[0], pts[0]], false);
        } else {
            self.path(pts, closed);
        }
        self.content.push_str("S\n");
    }

    fn polygon_fill(&mut self, pts: &[P], color: Color) {
        self.set_fill(color);
        self.set_alpha(color.a);
        self.path(pts, true);
        self.content.push_str("f\n");
    }

    fn ellipse(&mut self, min: P, max: P, style: &Style) {
        let path = self.ellipse_path(min, max);
        self.emit_closed(&path, style);
    }

    fn rect(&mut self, min: P, max: P, style: &Style) {
        let (x0, y0) = self.pt(min);
        let (x1, y1) = self.pt(max);
        let path = format!(
            "{} {} {} {} re\n",
            f(x0.min(x1)),
            f(y0.min(y1)),
            f((x1 - x0).abs()),
            f((y1 - y0).abs())
        );
        self.emit_closed(&path, style);
    }
}

/// Produce a single-page PDF with the drawing scaled 1 world unit = 1 pt.
pub fn render_pdf(shapes: &[Shape]) -> Result<Vec<u8>, String> {
    let bbox = shapes_bbox(shapes)
        .ok_or("nothing to export")?
        .expand(EXPORT_MARGIN);
    let scale = 1.0;
    let width = bbox.width() * scale;
    let height = bbox.height() * scale;
    let mut r = PdfRenderer {
        content: String::new(),
        offset: bbox.min,
        scale,
        height,
        alphas: BTreeMap::new(),
        current_alpha: None,
    };
    render_shapes(&mut r, shapes);

    let mut ext_gstates = String::new();
    for (alpha, idx) in &r.alphas {
        let a = f(*alpha as f32 / 255.0);
        let _ = write!(
            ext_gstates,
            "/GS{idx} << /Type /ExtGState /CA {a} /ca {a} >> "
        );
    }

    let objects = [
        "<< /Type /Catalog /Pages 2 0 R >>".to_string(),
        "<< /Type /Pages /Kids [3 0 R] /Count 1 >>".to_string(),
        format!(
            "<< /Type /Page /Parent 2 0 R /MediaBox [0 0 {} {}] /Contents 4 0 R /Resources << /ExtGState << {} >> >> >>",
            f(width),
            f(height),
            ext_gstates
        ),
        format!("<< /Length {} >>\nstream\n{}endstream", r.content.len(), r.content),
    ];

    let mut out = String::from("%PDF-1.4\n%\u{00e2}\u{00e3}\u{00cf}\u{00d3}\n");
    let mut offsets = Vec::new();
    for (i, obj) in objects.iter().enumerate() {
        offsets.push(out.len());
        let _ = write!(out, "{} 0 obj\n{}\nendobj\n", i + 1, obj);
    }
    let xref = out.len();
    let _ = write!(out, "xref\n0 {}\n0000000000 65535 f \n", objects.len() + 1);
    for o in offsets {
        let _ = writeln!(out, "{:010} 00000 n ", o);
    }
    let _ = write!(
        out,
        "trailer\n<< /Size {} /Root 1 0 R >>\nstartxref\n{}\n%%EOF\n",
        objects.len() + 1,
        xref
    );
    Ok(out.into_bytes())
}

#[cfg(test)]
mod tests_support {
    use super::*;
    use crate::model::{Kind, Shape, Style};

    pub fn sample() -> Vec<Shape> {
        vec![
            Shape {
                id: 1,
                kind: Kind::Line {
                    a: P::new(0.0, 0.0),
                    b: P::new(100.0, 50.0),
                },
                style: Style::default(),
            },
            Shape {
                id: 2,
                kind: Kind::Arrow {
                    a: P::new(0.0, 60.0),
                    b: P::new(100.0, 60.0),
                },
                style: Style::default(),
            },
            Shape {
                id: 3,
                kind: Kind::Dotted {
                    a: P::new(0.0, 80.0),
                    b: P::new(100.0, 80.0),
                },
                style: Style::default(),
            },
            Shape {
                id: 4,
                kind: Kind::Ellipse {
                    min: P::new(10.0, 100.0),
                    max: P::new(90.0, 160.0),
                },
                style: Style {
                    fill: Some(Color::rgba(200, 220, 255, 128)),
                    ..Style::default()
                },
            },
            Shape {
                id: 5,
                kind: Kind::Rect {
                    min: P::new(10.0, 170.0),
                    max: P::new(90.0, 230.0),
                },
                style: Style::default(),
            },
            Shape {
                id: 6,
                kind: Kind::Freehand {
                    points: (0..=12)
                        .map(|i| {
                            P::new(i as f32 * 8.0, 245.0 + if i % 2 == 0 { -8.0 } else { 8.0 })
                        })
                        .collect(),
                },
                style: Style::default(),
            },
        ]
    }
}

#[cfg(test)]
mod tests {
    use super::tests_support::sample;
    use super::*;

    #[test]
    fn png_has_signature_and_size() {
        let bytes = render_png(&sample(), 2.0, Some(Color::WHITE)).unwrap();
        assert_eq!(
            &bytes[..8],
            &[0x89, b'P', b'N', b'G', 0x0D, 0x0A, 0x1A, 0x0A]
        );
        // IHDR width/height
        let w = u32::from_be_bytes(bytes[16..20].try_into().unwrap());
        let h = u32::from_be_bytes(bytes[20..24].try_into().unwrap());
        assert!(w > 200 && h > 500, "{w}x{h}");
    }

    #[test]
    fn pdf_structure() {
        let bytes = render_pdf(&sample()).unwrap();
        let s = String::from_utf8_lossy(&bytes);
        assert!(s.starts_with("%PDF-1.4"));
        assert!(s.contains("/Type /Page "));
        assert!(s.contains(" re\n")); // rect
        assert!(s.contains(" c\n")); // ellipse and freehand curves
        assert!(
            s.matches(" c\n").count() > 4,
            "freehand should be emitted as cubic curves"
        );
        assert!(s.contains("] 0 d")); // dash
        assert!(s.contains("/GS0 gs"));
        assert!(s.trim_end().ends_with("%%EOF"));
        // xref offsets must point at "N 0 obj"
        let xref_pos: usize = s
            .rsplit("startxref\n")
            .next()
            .unwrap()
            .lines()
            .next()
            .unwrap()
            .parse()
            .unwrap();
        assert!(s[xref_pos..].starts_with("xref"));
        for (i, line) in s[xref_pos..].lines().skip(3).take(4).enumerate() {
            let off: usize = line[..10].parse().unwrap();
            assert!(
                s[off..].starts_with(&format!("{} 0 obj", i + 1)),
                "object {} offset wrong",
                i + 1
            );
        }
    }

    #[test]
    fn empty_export_errors() {
        assert!(render_pdf(&[]).is_err());
        assert!(render_png(&[], 1.0, None).is_err());
    }
}

#[cfg(test)]
mod sample_output {
    //! `VT_SAMPLE_DIR=/some/dir cargo test sample_files` writes sample.png / sample.pdf there.
    use super::tests_support::sample;
    use super::*;

    #[test]
    fn sample_files() {
        let Ok(dir) = std::env::var("VT_SAMPLE_DIR") else {
            return;
        };
        let shapes = sample();
        std::fs::write(
            format!("{dir}/sample.png"),
            render_png(&shapes, 3.0, Some(Color::WHITE)).unwrap(),
        )
        .unwrap();
        std::fs::write(format!("{dir}/sample.pdf"), render_pdf(&shapes).unwrap()).unwrap();
    }
}
