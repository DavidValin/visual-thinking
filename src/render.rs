//! Backend-agnostic rendering of shapes. The egui painter, the PNG rasteriser
//! and the PDF writer all implement [`Renderer`], so the canvas, the library
//! thumbnails and the exports always look the same.

use crate::model::{Color, Kind, Shape, Style, P};

/// Dash pattern (dash length, gap length) in world units.
pub type Dash = Option<(f32, f32)>;

pub trait Renderer {
    /// Stroke an open or closed polyline.
    fn polyline(&mut self, pts: &[P], style: &Style, dash: Dash, closed: bool);
    /// Fill a convex polygon.
    fn polygon_fill(&mut self, pts: &[P], color: Color);
    /// Ellipse inscribed in the rectangle `min`..`max`.
    fn ellipse(&mut self, min: P, max: P, style: &Style);
    /// Axis-aligned rectangle.
    fn rect(&mut self, min: P, max: P, style: &Style);
    /// Stroke a smooth path made of cubic Béziers. Backends without native
    /// curves get a flattened polyline.
    fn curve(&mut self, start: P, segs: &[Cubic], style: &Style) {
        let pts = flatten_cubics(start, segs, 1.0);
        self.polyline(&pts, style, None, false);
    }
}

pub fn arrow_head_len(width: f32) -> f32 {
    (width * 4.0).max(10.0)
}

pub fn dotted_pattern(width: f32) -> (f32, f32) {
    let d = width.max(1.5);
    (d * 1.2, d * 2.2)
}

/// Arrow head triangle for the arrow `a` -> `b`, plus the shortened shaft end.
pub fn arrow_geometry(a: P, b: P, width: f32) -> ([P; 3], P) {
    let dir = b - a;
    let len = dir.len().max(1e-3);
    let u = dir.scale(1.0 / len);
    let n = P::new(-u.y, u.x);
    let head = arrow_head_len(width).min(len);
    let base = b - u.scale(head);
    let half_w = head * 0.45;
    let tri = [b, base + n.scale(half_w), base - n.scale(half_w)];
    // Shaft stops a little inside the head so the stroke caps don't poke out.
    let shaft_end = b - u.scale(head * 0.7);
    (tri, shaft_end)
}

pub fn render_shape<R: Renderer + ?Sized>(r: &mut R, s: &Shape) {
    let st = &s.style;
    match &s.kind {
        Kind::Freehand { points } | Kind::Highlight { points } => match smooth_curve(points) {
            Some((start, segs)) if points.len() >= 3 => r.curve(start, &segs, st),
            _ => r.polyline(points, st, None, false),
        },
        Kind::Line { a, b } => r.polyline(&[*a, *b], st, None, false),
        Kind::Dotted { a, b } => r.polyline(&[*a, *b], st, Some(dotted_pattern(st.width)), false),
        Kind::Arrow { a, b } => {
            let (tri, shaft_end) = arrow_geometry(*a, *b, st.width);
            r.polyline(&[*a, shaft_end], st, None, false);
            r.polygon_fill(&tri, st.color);
        }
        Kind::Ellipse { min, max } => r.ellipse(*min, *max, st),
        Kind::Rect { min, max } => r.rect(*min, *max, st),
        Kind::Group { shapes } => shapes.iter().for_each(|c| render_shape(r, c)),
    }
}

pub fn render_shapes<R: Renderer + ?Sized>(r: &mut R, shapes: &[Shape]) {
    shapes.iter().for_each(|s| render_shape(r, s));
}

/// Four cubic Béziers approximating the ellipse inscribed in `min`..`max`.
/// Returns (start point, [(c1, c2, end); 4]).
pub fn ellipse_beziers(min: P, max: P) -> (P, [(P, P, P); 4]) {
    const K: f32 = 0.552_284_8;
    let c = P::new((min.x + max.x) * 0.5, (min.y + max.y) * 0.5);
    let rx = (max.x - min.x) * 0.5;
    let ry = (max.y - min.y) * 0.5;
    let (kx, ky) = (rx * K, ry * K);
    let start = P::new(c.x + rx, c.y);
    let segs = [
        (
            P::new(c.x + rx, c.y + ky),
            P::new(c.x + kx, c.y + ry),
            P::new(c.x, c.y + ry),
        ),
        (
            P::new(c.x - kx, c.y + ry),
            P::new(c.x - rx, c.y + ky),
            P::new(c.x - rx, c.y),
        ),
        (
            P::new(c.x - rx, c.y - ky),
            P::new(c.x - kx, c.y - ry),
            P::new(c.x, c.y - ry),
        ),
        (
            P::new(c.x + kx, c.y - ry),
            P::new(c.x + rx, c.y - ky),
            start,
        ),
    ];
    (start, segs)
}

/// A cubic Bézier segment: (control 1, control 2, end point).
pub type Cubic = (P, P, P);

/// Convert a freehand polyline into a smooth Catmull-Rom spline expressed as
/// cubic Béziers: returns the start point and one (c1, c2, end) per segment.
pub fn smooth_curve(points: &[P]) -> Option<(P, Vec<Cubic>)> {
    if points.len() < 2 {
        return None;
    }
    let n = points.len();
    let at = |i: isize| points[i.clamp(0, n as isize - 1) as usize];
    let mut segs = Vec::with_capacity(n - 1);
    for i in 0..n - 1 {
        let (p0, p1, p2, p3) = (
            at(i as isize - 1),
            at(i as isize),
            at(i as isize + 1),
            at(i as isize + 2),
        );
        let c1 = p1 + (p2 - p0).scale(1.0 / 6.0);
        let c2 = p2 - (p3 - p1).scale(1.0 / 6.0);
        segs.push((c1, c2, p2));
    }
    Some((points[0], segs))
}

/// Flatten cubic Béziers into a polyline. `scale` is the current world->pixel
/// factor, used to pick how many steps each segment needs.
pub fn flatten_cubics(start: P, segs: &[Cubic], scale: f32) -> Vec<P> {
    let mut out = Vec::with_capacity(segs.len() * 4 + 1);
    out.push(start);
    let mut p0 = start;
    for &(c1, c2, p3) in segs {
        let approx_len = (p0.dist(c1) + c1.dist(c2) + c2.dist(p3)) * scale;
        let steps = ((approx_len / 3.0).ceil() as usize).clamp(1, 24);
        for s in 1..=steps {
            let t = s as f32 / steps as f32;
            let u = 1.0 - t;
            let p = p0.scale(u * u * u)
                + c1.scale(3.0 * u * u * t)
                + c2.scale(3.0 * u * t * t)
                + p3.scale(t * t * t);
            out.push(p);
        }
        p0 = p3;
    }
    out
}

/// World -> screen mapping used by the canvas and thumbnails.
#[derive(Clone, Copy, Debug)]
pub struct Transform {
    /// Screen position of world origin.
    pub origin: egui::Pos2,
    pub zoom: f32,
}

impl Transform {
    pub fn to_screen(self, p: P) -> egui::Pos2 {
        egui::pos2(
            self.origin.x + p.x * self.zoom,
            self.origin.y + p.y * self.zoom,
        )
    }
    pub fn to_world(self, s: egui::Pos2) -> P {
        P::new(
            (s.x - self.origin.x) / self.zoom,
            (s.y - self.origin.y) / self.zoom,
        )
    }
    pub fn rect_to_screen(self, min: P, max: P) -> egui::Rect {
        egui::Rect::from_two_pos(self.to_screen(min), self.to_screen(max))
    }
    /// Transform that fits the world box `min`..`max` inside `target`, centred.
    pub fn fit(min: P, max: P, target: egui::Rect, max_zoom: f32) -> Transform {
        let w = (max.x - min.x).max(1e-3);
        let h = (max.y - min.y).max(1e-3);
        let zoom = (target.width() / w).min(target.height() / h).min(max_zoom);
        let cx = (min.x + max.x) * 0.5;
        let cy = (min.y + max.y) * 0.5;
        let origin = egui::pos2(target.center().x - cx * zoom, target.center().y - cy * zoom);
        Transform { origin, zoom }
    }
}

/// Renders onto an egui painter, applying a [`Transform`].
pub struct EguiRenderer<'a> {
    pub painter: &'a egui::Painter,
    pub t: Transform,
    /// Multiplies every alpha; used for ghost previews.
    pub opacity: f32,
}

impl<'a> EguiRenderer<'a> {
    pub fn new(painter: &'a egui::Painter, t: Transform) -> Self {
        Self {
            painter,
            t,
            opacity: 1.0,
        }
    }
    fn color(&self, c: Color) -> egui::Color32 {
        let a = (c.a as f32 * self.opacity).round().clamp(0.0, 255.0) as u8;
        Color::rgba(c.r, c.g, c.b, a).to_egui()
    }
    fn stroke(&self, st: &Style) -> egui::Stroke {
        egui::Stroke::new((st.width * self.t.zoom).max(0.75), self.color(st.color))
    }
}

impl<'a> Renderer for EguiRenderer<'a> {
    fn curve(&mut self, start: P, segs: &[Cubic], style: &Style) {
        let pts = flatten_cubics(start, segs, self.t.zoom);
        self.polyline(&pts, style, None, false);
    }

    fn polyline(&mut self, pts: &[P], style: &Style, dash: Dash, closed: bool) {
        if pts.is_empty() {
            return;
        }
        let mut sp: Vec<egui::Pos2> = pts.iter().map(|p| self.t.to_screen(*p)).collect();
        if closed {
            sp.push(sp[0]);
        }
        let stroke = self.stroke(style);
        if sp.len() == 1 {
            self.painter
                .circle_filled(sp[0], stroke.width * 0.5, stroke.color);
            return;
        }
        match dash {
            Some((d, g)) => {
                let shapes =
                    egui::Shape::dashed_line(&sp, stroke, d * self.t.zoom, g * self.t.zoom);
                self.painter.extend(shapes);
            }
            None => {
                self.painter.add(egui::Shape::line(sp, stroke));
            }
        }
    }

    fn polygon_fill(&mut self, pts: &[P], color: Color) {
        let sp: Vec<egui::Pos2> = pts.iter().map(|p| self.t.to_screen(*p)).collect();
        let c = self.color(color);
        self.painter.add(egui::Shape::convex_polygon(
            sp,
            c,
            egui::Stroke::new(1.0_f32, c),
        ));
    }

    fn ellipse(&mut self, min: P, max: P, style: &Style) {
        let r = self.t.rect_to_screen(min, max);
        let radius = r.size() * 0.5;
        if let Some(f) = style.fill {
            self.painter.add(egui::Shape::ellipse_filled(
                r.center(),
                radius,
                self.color(f),
            ));
        }
        self.painter.add(egui::Shape::ellipse_stroke(
            r.center(),
            radius,
            self.stroke(style),
        ));
    }

    fn rect(&mut self, min: P, max: P, style: &Style) {
        let r = self.t.rect_to_screen(min, max);
        if let Some(f) = style.fill {
            self.painter.rect_filled(r, 0.0, self.color(f));
        }
        self.painter.rect_stroke(r, 0.0, self.stroke(style));
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn spline_passes_through_points_and_is_smooth() {
        let pts = [
            P::new(0.0, 0.0),
            P::new(10.0, 10.0),
            P::new(20.0, 0.0),
            P::new(30.0, 10.0),
        ];
        let (start, segs) = smooth_curve(&pts).unwrap();
        assert_eq!(start, pts[0]);
        assert_eq!(segs.len(), 3);
        for (i, (_, _, end)) in segs.iter().enumerate() {
            assert_eq!(*end, pts[i + 1]);
        }
        // Tangent continuity at the interior point: c2 of seg0, p1, c1 of seg1 are collinear.
        let (_, c2a, p1) = segs[0];
        let (c1b, _, _) = segs[1];
        let d0 = p1 - c2a;
        let d1 = c1b - p1;
        let cross = d0.x * d1.y - d0.y * d1.x;
        assert!(cross.abs() < 1e-4, "tangents should be continuous: {cross}");
        // Flattening bends the straight chord: the midpoint of the first segment
        // lies off the straight line between the first two points.
        let flat = flatten_cubics(start, &segs, 4.0);
        assert!(flat.len() > 2 * pts.len());
        assert_eq!(*flat.last().unwrap(), pts[3]);
        let off_chord = flat
            .iter()
            .take(flat.len() / 3)
            .any(|p| (p.y - p.x).abs() > 0.3);
        assert!(off_chord, "curve should not be a straight polyline");
    }

    #[test]
    fn too_few_points_is_none() {
        assert!(smooth_curve(&[P::new(1.0, 1.0)]).is_none());
        assert!(smooth_curve(&[]).is_none());
    }
}
