//! Backend-agnostic rendering of shapes. The iced canvas, the PNG rasteriser
//! and the PDF writer all implement [`Renderer`], so the canvas, the library
//! thumbnails and the exports always look the same.

use crate::model::{Cap, Color, Kind, Shape, Style, P};
use iced::widget::canvas::{self, Frame, LineCap, LineDash, LineJoin, Path, Stroke};
use iced::{Point, Rectangle, Size};

/// Dash pattern (dash length, gap length) in world units.
pub type Dash = Option<(f32, f32)>;

/// A cubic Bézier segment: (control 1, control 2, end point).
pub type Cubic = (P, P, P);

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
pub fn ellipse_beziers(min: P, max: P) -> (P, [Cubic; 4]) {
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
    /// Screen position of the world origin.
    pub origin: Point,
    pub zoom: f32,
}

impl Transform {
    pub fn to_screen(self, p: P) -> Point {
        Point::new(
            self.origin.x + p.x * self.zoom,
            self.origin.y + p.y * self.zoom,
        )
    }
    pub fn to_world(self, s: Point) -> P {
        P::new(
            (s.x - self.origin.x) / self.zoom,
            (s.y - self.origin.y) / self.zoom,
        )
    }
    pub fn rect_to_screen(self, min: P, max: P) -> Rectangle {
        let a = self.to_screen(min);
        let b = self.to_screen(max);
        Rectangle::new(
            Point::new(a.x.min(b.x), a.y.min(b.y)),
            Size::new((b.x - a.x).abs(), (b.y - a.y).abs()),
        )
    }
    /// Transform that fits the world box `min`..`max` inside `target`, centred.
    pub fn fit(min: P, max: P, target: Rectangle, max_zoom: f32) -> Transform {
        let w = (max.x - min.x).max(1e-3);
        let h = (max.y - min.y).max(1e-3);
        let zoom = (target.width / w).min(target.height / h).min(max_zoom);
        let cx = (min.x + max.x) * 0.5;
        let cy = (min.y + max.y) * 0.5;
        let center = target.center();
        let origin = Point::new(center.x - cx * zoom, center.y - cy * zoom);
        Transform { origin, zoom }
    }
}

/// Renders onto an iced canvas frame, applying a [`Transform`].
pub struct IcedRenderer<'a> {
    pub frame: &'a mut Frame,
    pub t: Transform,
    /// Multiplies every alpha; used for ghost previews.
    pub opacity: f32,
}

impl<'a> IcedRenderer<'a> {
    pub fn new(frame: &'a mut Frame, t: Transform) -> Self {
        Self {
            frame,
            t,
            opacity: 1.0,
        }
    }
    fn color(&self, c: Color) -> iced::Color {
        let a = (c.a as f32 / 255.0) * self.opacity;
        iced::Color::from_rgba8(c.r, c.g, c.b, a)
    }
    fn stroke_with<'s>(&self, st: &Style, segs: &'s [f32]) -> Stroke<'s> {
        Stroke {
            style: canvas::stroke::Style::Solid(self.color(st.color)),
            width: (st.width * self.t.zoom).max(0.75),
            line_cap: match st.cap {
                Cap::Round => LineCap::Round,
                Cap::Butt => LineCap::Butt,
            },
            line_join: LineJoin::Round,
            line_dash: LineDash {
                segments: segs,
                offset: 0,
            },
        }
    }
    fn screen_path(&self, pts: &[P], closed: bool) -> Path {
        let t = self.t;
        Path::new(|b| {
            for (i, p) in pts.iter().enumerate() {
                let s = t.to_screen(*p);
                if i == 0 {
                    b.move_to(s);
                } else {
                    b.line_to(s);
                }
            }
            if closed {
                b.close();
            }
        })
    }
}

impl<'a> Renderer for IcedRenderer<'a> {
    fn polyline(&mut self, pts: &[P], style: &Style, dash: Dash, closed: bool) {
        if pts.is_empty() {
            return;
        }
        if pts.len() == 1 {
            let c = self.t.to_screen(pts[0]);
            let r = (style.width * self.t.zoom * 0.5).max(0.75);
            let color = self.color(style.color);
            self.frame.fill(&Path::circle(c, r), color);
            return;
        }
        let path = self.screen_path(pts, closed);
        let segs: [f32; 2] = match dash {
            Some((d, g)) => [d * self.t.zoom, g * self.t.zoom],
            None => [0.0, 0.0],
        };
        let stroke = if dash.is_some() {
            self.stroke_with(style, &segs)
        } else {
            self.stroke_with(style, &[])
        };
        self.frame.stroke(&path, stroke);
    }

    fn polygon_fill(&mut self, pts: &[P], color: Color) {
        let path = self.screen_path(pts, true);
        let c = self.color(color);
        self.frame.fill(&path, c);
    }

    fn ellipse(&mut self, min: P, max: P, style: &Style) {
        let (start, segs) = ellipse_beziers(min, max);
        let t = self.t;
        let path = Path::new(|b| {
            b.move_to(t.to_screen(start));
            for (c1, c2, e) in segs {
                b.bezier_curve_to(t.to_screen(c1), t.to_screen(c2), t.to_screen(e));
            }
            b.close();
        });
        if let Some(f) = style.fill {
            let c = self.color(f);
            self.frame.fill(&path, c);
        }
        let stroke = self.stroke_with(style, &[]);
        self.frame.stroke(&path, stroke);
    }

    fn rect(&mut self, min: P, max: P, style: &Style) {
        let r = self.t.rect_to_screen(min, max);
        let path = Path::rectangle(r.position(), r.size());
        if let Some(f) = style.fill {
            let c = self.color(f);
            self.frame.fill(&path, c);
        }
        let stroke = self.stroke_with(style, &[]);
        self.frame.stroke(&path, stroke);
    }

    fn curve(&mut self, start: P, segs: &[Cubic], style: &Style) {
        let t = self.t;
        let path = Path::new(|b| {
            b.move_to(t.to_screen(start));
            for &(c1, c2, e) in segs {
                b.bezier_curve_to(t.to_screen(c1), t.to_screen(c2), t.to_screen(e));
            }
        });
        let stroke = self.stroke_with(style, &[]);
        self.frame.stroke(&path, stroke);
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
        let (_, c2a, p1) = segs[0];
        let (c1b, _, _) = segs[1];
        let d0 = p1 - c2a;
        let d1 = c1b - p1;
        let cross = d0.x * d1.y - d0.y * d1.x;
        assert!(cross.abs() < 1e-4, "tangents should be continuous: {cross}");
        let flat = flatten_cubics(start, &segs, 4.0);
        assert!(flat.len() > 2 * pts.len());
        assert_eq!(*flat.last().unwrap(), pts[3]);
    }

    #[test]
    fn transform_roundtrip_and_fit() {
        let t = Transform {
            origin: Point::new(40.0, 40.0),
            zoom: 2.0,
        };
        let p = P::new(10.0, -5.0);
        let back = t.to_world(t.to_screen(p));
        assert!(back.dist(p) < 1e-5);
        let f = Transform::fit(
            P::new(0.0, 0.0),
            P::new(100.0, 50.0),
            Rectangle::new(Point::ORIGIN, Size::new(200.0, 200.0)),
            10.0,
        );
        assert!((f.zoom - 2.0).abs() < 1e-5);
        assert!((f.to_screen(P::new(50.0, 25.0)).x - 100.0).abs() < 1e-4);
    }
}
