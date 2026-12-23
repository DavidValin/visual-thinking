//! Vector document model: points, colours, shapes, bounding boxes and hit testing.

use serde::{Deserialize, Serialize};
use std::ops::{Add, Sub};

/// A point / vector in canvas ("world") coordinates.
#[derive(Clone, Copy, Debug, Default, PartialEq, Serialize, Deserialize)]
pub struct P {
    pub x: f32,
    pub y: f32,
}

impl P {
    pub const fn new(x: f32, y: f32) -> Self {
        Self { x, y }
    }
    pub fn dist(self, o: P) -> f32 {
        ((self.x - o.x).powi(2) + (self.y - o.y).powi(2)).sqrt()
    }
    pub fn len(self) -> f32 {
        (self.x * self.x + self.y * self.y).sqrt()
    }
    pub fn scale(self, f: f32) -> P {
        P::new(self.x * f, self.y * f)
    }
    pub fn min(self, o: P) -> P {
        P::new(self.x.min(o.x), self.y.min(o.y))
    }
    pub fn max(self, o: P) -> P {
        P::new(self.x.max(o.x), self.y.max(o.y))
    }
}

impl Add for P {
    type Output = P;
    fn add(self, o: P) -> P {
        P::new(self.x + o.x, self.y + o.y)
    }
}

impl Sub for P {
    type Output = P;
    fn sub(self, o: P) -> P {
        P::new(self.x - o.x, self.y - o.y)
    }
}

impl From<egui::Pos2> for P {
    fn from(p: egui::Pos2) -> Self {
        P::new(p.x, p.y)
    }
}

impl From<P> for egui::Pos2 {
    fn from(p: P) -> Self {
        egui::pos2(p.x, p.y)
    }
}

impl From<egui::Vec2> for P {
    fn from(v: egui::Vec2) -> Self {
        P::new(v.x, v.y)
    }
}

/// sRGB colour with alpha.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct Color {
    pub r: u8,
    pub g: u8,
    pub b: u8,
    pub a: u8,
}

impl Color {
    pub const fn rgba(r: u8, g: u8, b: u8, a: u8) -> Self {
        Self { r, g, b, a }
    }
    pub const fn rgb(r: u8, g: u8, b: u8) -> Self {
        Self::rgba(r, g, b, 255)
    }
    pub const BLACK: Color = Color::rgb(30, 30, 30);
    pub const WHITE: Color = Color::rgb(255, 255, 255);

    pub fn to_egui(self) -> egui::Color32 {
        egui::Color32::from_rgba_unmultiplied(self.r, self.g, self.b, self.a)
    }
    pub fn from_egui(c: egui::Color32) -> Self {
        let [r, g, b, a] = c.to_srgba_unmultiplied();
        Self::rgba(r, g, b, a)
    }
}

/// Line cap style. Highlighter strokes use flat caps like a real marker.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Deserialize, Default)]
pub enum Cap {
    #[default]
    Round,
    Butt,
}

/// Stroke / fill style shared by every shape.
#[derive(Clone, Copy, Debug, PartialEq, Serialize, Deserialize)]
pub struct Style {
    pub color: Color,
    pub width: f32,
    pub fill: Option<Color>,
    #[serde(default)]
    pub cap: Cap,
}

impl Default for Style {
    fn default() -> Self {
        Self {
            color: Color::BLACK,
            width: 2.0,
            fill: None,
            cap: Cap::Round,
        }
    }
}

/// Geometry of a shape. Everything is stored in world coordinates.
#[derive(Clone, Debug, Serialize, Deserialize)]
pub enum Kind {
    Freehand {
        points: Vec<P>,
    },
    /// A wide translucent marker stroke.
    Highlight {
        points: Vec<P>,
    },
    Line {
        a: P,
        b: P,
    },
    Dotted {
        a: P,
        b: P,
    },
    Arrow {
        a: P,
        b: P,
    },
    Ellipse {
        min: P,
        max: P,
    },
    Rect {
        min: P,
        max: P,
    },
    /// A library image placed on the canvas: behaves as a single object.
    Group {
        shapes: Vec<Shape>,
    },
}

#[derive(Clone, Debug, Serialize, Deserialize)]
pub struct Shape {
    pub id: u64,
    pub kind: Kind,
    pub style: Style,
}

/// Axis-aligned bounding box.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct BBox {
    pub min: P,
    pub max: P,
}

impl BBox {
    pub fn from_points<'a>(pts: impl IntoIterator<Item = &'a P>) -> Option<BBox> {
        let mut it = pts.into_iter();
        let first = *it.next()?;
        let mut b = BBox {
            min: first,
            max: first,
        };
        for p in it {
            b.min = b.min.min(*p);
            b.max = b.max.max(*p);
        }
        Some(b)
    }
    pub fn from_corners(a: P, b: P) -> BBox {
        BBox {
            min: a.min(b),
            max: a.max(b),
        }
    }
    pub fn union(self, o: BBox) -> BBox {
        BBox {
            min: self.min.min(o.min),
            max: self.max.max(o.max),
        }
    }
    pub fn expand(self, pad: f32) -> BBox {
        BBox {
            min: P::new(self.min.x - pad, self.min.y - pad),
            max: P::new(self.max.x + pad, self.max.y + pad),
        }
    }
    pub fn width(&self) -> f32 {
        self.max.x - self.min.x
    }
    pub fn height(&self) -> f32 {
        self.max.y - self.min.y
    }
    pub fn center(&self) -> P {
        P::new(
            (self.min.x + self.max.x) * 0.5,
            (self.min.y + self.max.y) * 0.5,
        )
    }
    pub fn contains(&self, p: P) -> bool {
        p.x >= self.min.x && p.x <= self.max.x && p.y >= self.min.y && p.y <= self.max.y
    }
    pub fn intersects(&self, o: &BBox) -> bool {
        self.min.x <= o.max.x
            && o.min.x <= self.max.x
            && self.min.y <= o.max.y
            && o.min.y <= self.max.y
    }
}

/// Distance from `p` to the segment `a`-`b`.
pub fn seg_dist(p: P, a: P, b: P) -> f32 {
    let ab = b - a;
    let l2 = ab.x * ab.x + ab.y * ab.y;
    if l2 <= f32::EPSILON {
        return p.dist(a);
    }
    let t = (((p.x - a.x) * ab.x + (p.y - a.y) * ab.y) / l2).clamp(0.0, 1.0);
    p.dist(a + ab.scale(t))
}

fn polyline_hit(pts: &[P], p: P, tol: f32) -> bool {
    if pts.len() == 1 {
        return pts[0].dist(p) <= tol;
    }
    pts.windows(2).any(|w| seg_dist(p, w[0], w[1]) <= tol)
}

impl Shape {
    /// Geometric bounding box, padded by half the stroke width.
    pub fn bbox(&self) -> BBox {
        let pad = self.style.width * 0.5;
        let b = match &self.kind {
            Kind::Freehand { points } | Kind::Highlight { points } => BBox::from_points(points)
                .unwrap_or(BBox {
                    min: P::default(),
                    max: P::default(),
                }),
            Kind::Line { a, b } | Kind::Dotted { a, b } => BBox::from_corners(*a, *b),
            Kind::Arrow { a, b } => BBox::from_corners(*a, *b)
                .expand(crate::render::arrow_head_len(self.style.width) * 0.5),
            Kind::Ellipse { min, max } | Kind::Rect { min, max } => BBox::from_corners(*min, *max),
            Kind::Group { shapes } => {
                return shapes
                    .iter()
                    .map(|s| s.bbox())
                    .reduce(|a, b| a.union(b))
                    .unwrap_or(BBox {
                        min: P::default(),
                        max: P::default(),
                    });
            }
        };
        b.expand(pad)
    }

    pub fn translate(&mut self, d: P) {
        match &mut self.kind {
            Kind::Freehand { points } | Kind::Highlight { points } => {
                points.iter_mut().for_each(|p| *p = *p + d)
            }
            Kind::Line { a, b } | Kind::Dotted { a, b } | Kind::Arrow { a, b } => {
                *a = *a + d;
                *b = *b + d;
            }
            Kind::Ellipse { min, max } | Kind::Rect { min, max } => {
                *min = *min + d;
                *max = *max + d;
            }
            Kind::Group { shapes } => shapes.iter_mut().for_each(|s| s.translate(d)),
        }
    }

    /// Uniformly scale the geometry (and stroke width) about `origin`.
    pub fn scale_about(&mut self, origin: P, f: f32) {
        let sc = |p: &mut P| *p = origin + (*p - origin).scale(f);
        match &mut self.kind {
            Kind::Freehand { points } | Kind::Highlight { points } => {
                points.iter_mut().for_each(sc)
            }
            Kind::Line { a, b } | Kind::Dotted { a, b } | Kind::Arrow { a, b } => {
                sc(a);
                sc(b);
            }
            Kind::Ellipse { min, max } | Kind::Rect { min, max } => {
                sc(min);
                sc(max);
                let (lo, hi) = (min.min(*max), min.max(*max));
                *min = lo;
                *max = hi;
            }
            Kind::Group { shapes } => shapes.iter_mut().for_each(|s| s.scale_about(origin, f)),
        }
        if !matches!(self.kind, Kind::Group { .. }) {
            self.style.width = (self.style.width * f).max(0.5);
        }
    }

    /// Normalise min/max ordering of rectangles & ellipses.
    pub fn normalize(&mut self) {
        if let Kind::Ellipse { min, max } | Kind::Rect { min, max } = &mut self.kind {
            let (lo, hi) = (min.min(*max), min.max(*max));
            *min = lo;
            *max = hi;
        }
    }

    /// True for shapes too small to be worth keeping (accidental clicks).
    pub fn is_degenerate(&self) -> bool {
        match &self.kind {
            Kind::Freehand { points } | Kind::Highlight { points } => points.is_empty(),
            Kind::Line { a, b } | Kind::Dotted { a, b } | Kind::Arrow { a, b } => a.dist(*b) < 1.0,
            Kind::Ellipse { min, max } | Kind::Rect { min, max } => {
                (max.x - min.x).abs() < 1.0 || (max.y - min.y).abs() < 1.0
            }
            Kind::Group { shapes } => shapes.is_empty(),
        }
    }

    /// Does the point `p` (world coords) hit this shape, with tolerance `tol`?
    pub fn hit(&self, p: P, tol: f32) -> bool {
        let tol = tol + self.style.width * 0.5;
        match &self.kind {
            Kind::Freehand { points } | Kind::Highlight { points } => polyline_hit(points, p, tol),
            Kind::Line { a, b } | Kind::Dotted { a, b } | Kind::Arrow { a, b } => {
                seg_dist(p, *a, *b) <= tol
            }
            Kind::Rect { min, max } => {
                let outer = BBox {
                    min: *min,
                    max: *max,
                }
                .expand(tol);
                if !outer.contains(p) {
                    return false;
                }
                if self.style.fill.is_some() {
                    return true;
                }
                let inner = BBox {
                    min: *min,
                    max: *max,
                }
                .expand(-tol);
                inner.width() <= 0.0 || inner.height() <= 0.0 || !inner.contains(p)
            }
            Kind::Ellipse { min, max } => {
                let c = P::new((min.x + max.x) * 0.5, (min.y + max.y) * 0.5);
                let rx = ((max.x - min.x) * 0.5).max(0.01);
                let ry = ((max.y - min.y) * 0.5).max(0.01);
                let nx = (p.x - c.x) / rx;
                let ny = (p.y - c.y) / ry;
                let r = (nx * nx + ny * ny).sqrt();
                let band = tol / rx.min(ry);
                if self.style.fill.is_some() {
                    r <= 1.0 + band
                } else {
                    (r - 1.0).abs() <= band
                }
            }
            Kind::Group { .. } => self.bbox().expand(tol).contains(p),
        }
    }
}

/// Bounding box of a set of shapes.
pub fn shapes_bbox(shapes: &[Shape]) -> Option<BBox> {
    shapes.iter().map(|s| s.bbox()).reduce(|a, b| a.union(b))
}

#[cfg(test)]
mod tests {
    use super::*;

    fn line(a: P, b: P) -> Shape {
        Shape {
            id: 1,
            kind: Kind::Line { a, b },
            style: Style::default(),
        }
    }

    #[test]
    fn segment_distance() {
        assert!(
            (seg_dist(P::new(5.0, 3.0), P::new(0.0, 0.0), P::new(10.0, 0.0)) - 3.0).abs() < 1e-5
        );
        assert!(
            (seg_dist(P::new(-4.0, 0.0), P::new(0.0, 0.0), P::new(10.0, 0.0)) - 4.0).abs() < 1e-5
        );
    }

    #[test]
    fn line_hit_and_bbox() {
        let s = line(P::new(0.0, 0.0), P::new(100.0, 0.0));
        assert!(s.hit(P::new(50.0, 2.0), 3.0));
        assert!(!s.hit(P::new(50.0, 20.0), 3.0));
        let b = s.bbox();
        assert_eq!(b.min, P::new(-1.0, -1.0));
        assert_eq!(b.max, P::new(101.0, 1.0));
    }

    #[test]
    fn rect_hit_outline_only_when_unfilled() {
        let mut s = Shape {
            id: 2,
            kind: Kind::Rect {
                min: P::new(0.0, 0.0),
                max: P::new(100.0, 100.0),
            },
            style: Style::default(),
        };
        assert!(s.hit(P::new(1.0, 50.0), 3.0));
        assert!(!s.hit(P::new(50.0, 50.0), 3.0));
        s.style.fill = Some(Color::WHITE);
        assert!(s.hit(P::new(50.0, 50.0), 3.0));
    }

    #[test]
    fn translate_group() {
        let mut g = Shape {
            id: 3,
            kind: Kind::Group {
                shapes: vec![line(P::new(0.0, 0.0), P::new(10.0, 10.0))],
            },
            style: Style::default(),
        };
        g.translate(P::new(5.0, 5.0));
        let b = g.bbox();
        assert_eq!(b.center(), P::new(10.0, 10.0));
    }
}

/// Partially erase a polyline: every part of it within `radius` of the
/// capsule `a`-`b` (the eraser's movement this frame) is removed. Returns the
/// surviving pieces, each with at least two points.
pub fn erase_polyline(points: &[P], a: P, b: P, radius: f32) -> Vec<Vec<P>> {
    if points.is_empty() {
        return Vec::new();
    }
    // Resample so no two consecutive points are further apart than half the
    // radius; otherwise a long straight segment could pass through the eraser
    // without any of its points being inside.
    let step = (radius * 0.5).max(0.5);
    let mut dense: Vec<P> = Vec::with_capacity(points.len() * 2);
    dense.push(points[0]);
    for w in points.windows(2) {
        let (p, q) = (w[0], w[1]);
        let d = p.dist(q);
        let n = (d / step).ceil().max(1.0) as usize;
        for i in 1..=n {
            let t = i as f32 / n as f32;
            dense.push(p + (q - p).scale(t));
        }
    }
    let mut pieces = Vec::new();
    let mut run: Vec<P> = Vec::new();
    for p in dense {
        if seg_dist(p, a, b) <= radius {
            if run.len() >= 2 {
                pieces.push(std::mem::take(&mut run));
            } else {
                run.clear();
            }
        } else {
            run.push(p);
        }
    }
    if run.len() >= 2 {
        pieces.push(run);
    }
    pieces
}

#[cfg(test)]
mod erase_tests {
    use super::*;

    #[test]
    fn eraser_splits_a_stroke_in_two() {
        let pts = vec![P::new(0.0, 0.0), P::new(100.0, 0.0)];
        let pieces = erase_polyline(&pts, P::new(50.0, -10.0), P::new(50.0, 10.0), 5.0);
        assert_eq!(pieces.len(), 2, "{pieces:?}");
        assert!(pieces[0].iter().all(|p| p.x < 45.5));
        assert!(pieces[1].iter().all(|p| p.x > 54.5));
        assert_eq!(pieces[0][0], P::new(0.0, 0.0));
        assert_eq!(*pieces[1].last().unwrap(), P::new(100.0, 0.0));
    }

    #[test]
    fn eraser_misses_and_removes_whole() {
        let pts = vec![P::new(0.0, 0.0), P::new(10.0, 10.0), P::new(20.0, 0.0)];
        let untouched = erase_polyline(&pts, P::new(0.0, 50.0), P::new(20.0, 50.0), 5.0);
        assert_eq!(untouched.len(), 1);
        assert_eq!(untouched[0][0], pts[0]);
        assert_eq!(*untouched[0].last().unwrap(), pts[2]);
        assert!(
            untouched[0].contains(&pts[1]),
            "resampling keeps the original points"
        );
        let gone = erase_polyline(&pts, P::new(-5.0, 5.0), P::new(25.0, 5.0), 20.0);
        assert!(gone.is_empty());
    }
}

#[cfg(test)]
mod scale_tests {
    use super::*;

    #[test]
    fn scale_about_anchor_keeps_anchor_fixed() {
        let mut s = Shape {
            id: 1,
            kind: Kind::Rect {
                min: P::new(10.0, 10.0),
                max: P::new(30.0, 20.0),
            },
            style: Style {
                width: 2.0,
                ..Style::default()
            },
        };
        s.scale_about(P::new(10.0, 10.0), 2.0);
        let Kind::Rect { min, max } = s.kind else {
            panic!()
        };
        assert_eq!(min, P::new(10.0, 10.0));
        assert_eq!(max, P::new(50.0, 30.0));
        assert_eq!(s.style.width, 4.0);
    }
}
