//! Canvas programs: the drawing canvas, library thumbnails and tool icons.

use crate::app::{App, CanvasEvent, Drag, Message, Tool, GRID_STEP};
use crate::model::{shapes_bbox, Shape, P};
use crate::render::{render_shape, render_shapes, IcedRenderer, Transform};
use crate::settings::{CursorMode, EraserMode};
use iced::widget::canvas::{self, Action, Event, Frame, Geometry, LineDash, Path, Stroke};
use iced::{mouse, touch, Color, Point, Rectangle, Renderer, Size, Theme};

const ACCENT: Color = Color::from_rgb(0.0, 0.47, 0.84);

// --------------------------------------------------------- main canvas ----

pub struct CanvasView<'a> {
    pub app: &'a App,
}

#[derive(Default)]
pub struct CanvasState {
    pressed: bool,
    inside: bool,
    /// The finger (or stylus contact) currently drawing, for touch screens.
    finger: Option<touch::Finger>,
}

impl canvas::Program<Message> for CanvasView<'_> {
    type State = CanvasState;

    fn update(
        &self,
        state: &mut CanvasState,
        event: &Event,
        bounds: Rectangle,
        cursor: mouse::Cursor,
    ) -> Option<Action<Message>> {
        let local = |p: Point| Point::new(p.x - bounds.x, p.y - bounds.y);
        let publish =
            |ev: CanvasEvent| Some(Action::publish(Message::Canvas(bounds, ev)).and_capture());
        match event {
            Event::Mouse(mouse::Event::CursorMoved { .. }) => {
                if let Some(p) = cursor.position_in(bounds) {
                    state.inside = true;
                    Some(Action::publish(Message::Canvas(
                        bounds,
                        CanvasEvent::Move(p),
                    )))
                } else if state.pressed {
                    cursor.position().map(|p| {
                        Action::publish(Message::Canvas(bounds, CanvasEvent::Move(local(p))))
                    })
                } else if state.inside {
                    state.inside = false;
                    Some(Action::publish(Message::Canvas(bounds, CanvasEvent::Leave)))
                } else {
                    None
                }
            }
            Event::Mouse(mouse::Event::ButtonPressed(b)) => {
                let p = cursor.position_in(bounds)?;
                state.pressed = true;
                publish(CanvasEvent::Press(*b, p))
            }
            Event::Mouse(mouse::Event::ButtonReleased(b)) => {
                if !state.pressed {
                    return None;
                }
                state.pressed = false;
                let p = cursor.position().map(local).unwrap_or(Point::ORIGIN);
                publish(CanvasEvent::Release(*b, p))
            }
            Event::Mouse(mouse::Event::WheelScrolled { delta }) => {
                let p = cursor.position_in(bounds)?;
                let (dx, dy) = match *delta {
                    mouse::ScrollDelta::Lines { x, y } => (x * 40.0, y * 40.0),
                    mouse::ScrollDelta::Pixels { x, y } => (x, y),
                };
                publish(CanvasEvent::Scroll(dx, dy, p))
            }
            // Touch screens and pens that report as touch: the first contact
            // inside the canvas acts like the left mouse button.
            Event::Touch(touch::Event::FingerPressed { id, position }) => {
                if state.finger.is_some() || !bounds.contains(*position) {
                    return None;
                }
                state.finger = Some(*id);
                state.inside = true;
                publish(CanvasEvent::Press(mouse::Button::Left, local(*position)))
            }
            Event::Touch(touch::Event::FingerMoved { id, position }) => {
                if state.finger != Some(*id) {
                    return None;
                }
                publish(CanvasEvent::Move(local(*position)))
            }
            Event::Touch(
                touch::Event::FingerLifted { id, position }
                | touch::Event::FingerLost { id, position },
            ) => {
                if state.finger != Some(*id) {
                    return None;
                }
                state.finger = None;
                state.inside = false;
                publish(CanvasEvent::Release(mouse::Button::Left, local(*position)))
            }
            _ => None,
        }
    }

    fn draw(
        &self,
        _state: &CanvasState,
        renderer: &Renderer,
        _theme: &Theme,
        bounds: Rectangle,
        _cursor: mouse::Cursor,
    ) -> Vec<Geometry> {
        let app = self.app;
        let t = app.transform();
        if app.cached_version.get() != app.doc_version {
            app.cache.clear();
            app.cached_version.set(app.doc_version);
        }
        let base = app.cache.draw(renderer, bounds.size(), |frame| {
            frame.fill_rectangle(Point::ORIGIN, bounds.size(), Color::WHITE);
            if app.settings.show_grid {
                draw_grid(frame, bounds.size(), t);
            }
            let mut r = IcedRenderer::new(frame, t);
            render_shapes(&mut r, &app.shapes);
        });

        let mut frame = Frame::new(renderer, bounds.size());
        {
            let mut r = IcedRenderer::new(&mut frame, t);
            if let Some(Drag::Drawing(s)) = &app.drag {
                render_shape(&mut r, s);
            }
        }
        // Selection outlines.
        for s in app.shapes.iter().filter(|s| app.selection.contains(&s.id)) {
            let b = s.bbox();
            let sr = t.rect_to_screen(b.min, b.max);
            dashed_rect(&mut frame, expand(sr, 4.0), ACCENT, &[5.0, 4.0]);
        }
        match &app.drag {
            Some(Drag::Rubber { start, current }) => {
                let sr = t.rect_to_screen(*start, *current);
                frame.fill_rectangle(sr.position(), sr.size(), Color { a: 0.12, ..ACCENT });
                frame.stroke(
                    &Path::rectangle(sr.position(), sr.size()),
                    Stroke::default().with_color(ACCENT).with_width(1.0),
                );
            }
            Some(Drag::EraseArea { start, current }) => {
                let sr = t.rect_to_screen(*start, *current);
                let red = Color::from_rgb8(220, 60, 60);
                frame.fill_rectangle(sr.position(), sr.size(), Color { a: 0.10, ..red });
                dashed_rect(&mut frame, sr, red, &[5.0, 4.0]);
            }
            _ => {}
        }
        // Ghost of a library image being dragged in.
        if app.lib_drag_active {
            if let Some((lib, id)) = app.lib_drag {
                if let Some(item) = app
                    .libs
                    .libraries
                    .get(lib)
                    .and_then(|l| l.items.iter().find(|i| i.id == id))
                {
                    let p = app.pointer_window;
                    if bounds.contains(p) {
                        let local = Point::new(p.x - bounds.x, p.y - bounds.y);
                        let origin = Point::new(
                            local.x - item.width * 0.5 * t.zoom,
                            local.y - item.height * 0.5 * t.zoom,
                        );
                        let mut r = IcedRenderer::new(
                            &mut frame,
                            Transform {
                                origin,
                                zoom: t.zoom,
                            },
                        );
                        r.opacity = 0.6;
                        render_shapes(&mut r, &item.shapes);
                    }
                }
            }
        }
        // Drawing cursor.
        if let Some(p) = app.hover {
            let over_ui = app.dialog.is_some() || app.settings_open || app.overlay.is_some();
            if !over_ui && !app.space_down {
                match app.tool {
                    Tool::Select => {}
                    Tool::Eraser if app.settings.eraser_mode != EraserMode::Area => {
                        let gray = Color::from_rgb8(70, 70, 70);
                        frame.stroke(
                            &Path::circle(p, app.settings.eraser_radius * t.zoom),
                            Stroke::default().with_color(gray).with_width(1.0),
                        );
                        frame.fill(&Path::circle(p, 1.5), gray);
                    }
                    Tool::Eraser => {}
                    _ => {
                        if app.settings.cursor == CursorMode::Dot {
                            frame
                                .fill(&Path::circle(p, app.settings.cursor_dot_size), Color::BLACK);
                        }
                    }
                }
            }
        }
        vec![base, frame.into_geometry()]
    }

    fn mouse_interaction(
        &self,
        _state: &CanvasState,
        bounds: Rectangle,
        cursor: mouse::Cursor,
    ) -> mouse::Interaction {
        let app = self.app;
        let Some(p) = cursor.position_in(bounds) else {
            return mouse::Interaction::default();
        };
        if app.dialog.is_some() || app.settings_open || app.overlay.is_some() {
            return mouse::Interaction::default();
        }
        if let Some(Drag::Pan { .. }) = app.drag {
            return mouse::Interaction::Grabbing;
        }
        if app.space_down {
            return mouse::Interaction::Grab;
        }
        match (&app.drag, app.tool) {
            (Some(Drag::Moving { .. }), _) => mouse::Interaction::Grabbing,
            (Some(Drag::Scaling { .. }), _) => mouse::Interaction::ResizingDiagonallyDown,
            (_, Tool::Select) => {
                let world = app.transform().to_world(p);
                match app.hit_test(world, app.hit_tolerance()) {
                    Some(id) if app.selection.contains(&id) => {
                        if app.modifiers.shift() {
                            mouse::Interaction::ResizingDiagonallyDown
                        } else {
                            mouse::Interaction::Move
                        }
                    }
                    Some(_) => mouse::Interaction::Pointer,
                    None => mouse::Interaction::Idle,
                }
            }
            (_, Tool::Eraser) => {
                if app.settings.eraser_mode == EraserMode::Area {
                    mouse::Interaction::Crosshair
                } else {
                    mouse::Interaction::Hidden
                }
            }
            _ => match app.settings.cursor {
                CursorMode::Crosshair => mouse::Interaction::Crosshair,
                CursorMode::Dot | CursorMode::Hidden => mouse::Interaction::Hidden,
            },
        }
    }
}

fn expand(r: Rectangle, by: f32) -> Rectangle {
    Rectangle::new(
        Point::new(r.x - by, r.y - by),
        Size::new(r.width + 2.0 * by, r.height + 2.0 * by),
    )
}

fn dashed_rect(frame: &mut Frame, r: Rectangle, color: Color, segments: &[f32]) {
    let path = Path::rectangle(r.position(), r.size());
    frame.stroke(
        &path,
        Stroke {
            style: canvas::stroke::Style::Solid(color),
            width: 1.0,
            line_dash: LineDash {
                segments,
                offset: 0,
            },
            ..Stroke::default()
        },
    );
}

fn draw_grid(frame: &mut Frame, size: Size, t: Transform) {
    let step = GRID_STEP * t.zoom;
    if step < 9.0 {
        return;
    }
    let color = Color::from_rgb8(205, 205, 205);
    let min_w = t.to_world(Point::ORIGIN);
    let max_w = t.to_world(Point::new(size.width, size.height));
    let x0 = (min_w.x / GRID_STEP).floor() * GRID_STEP;
    let y0 = (min_w.y / GRID_STEP).floor() * GRID_STEP;
    let mut y = y0;
    while y <= max_w.y {
        let mut x = x0;
        while x <= max_w.x {
            let s = t.to_screen(P::new(x, y));
            frame.fill_rectangle(Point::new(s.x - 1.0, s.y - 1.0), Size::new(2.0, 2.0), color);
            x += GRID_STEP;
        }
        y += GRID_STEP;
    }
}

// ----------------------------------------------------------- thumbnails ---

pub struct ThumbView<'a> {
    pub shapes: &'a [Shape],
    pub width: f32,
    pub height: f32,
}

impl canvas::Program<Message> for ThumbView<'_> {
    type State = ();

    fn draw(
        &self,
        _state: &(),
        renderer: &Renderer,
        _theme: &Theme,
        bounds: Rectangle,
        _cursor: mouse::Cursor,
    ) -> Vec<Geometry> {
        let mut frame = Frame::new(renderer, bounds.size());
        let inner = Rectangle::new(
            Point::new(10.0, 10.0),
            Size::new(bounds.width - 20.0, bounds.height - 20.0),
        );
        let (min, max) = shapes_bbox(self.shapes).map(|b| (b.min, b.max)).unwrap_or((
            P::new(0.0, 0.0),
            P::new(self.width.max(1.0), self.height.max(1.0)),
        ));
        let t = Transform::fit(min, max, inner, 2.0);
        let mut r = IcedRenderer::new(&mut frame, t);
        render_shapes(&mut r, self.shapes);
        vec![frame.into_geometry()]
    }
}

// ----------------------------------------------------------------- icons --

pub struct IconView {
    pub tool: Tool,
    pub color: Color,
    pub accent: Color,
}

impl canvas::Program<Message> for IconView {
    type State = ();

    fn draw(
        &self,
        _state: &(),
        renderer: &Renderer,
        _theme: &Theme,
        bounds: Rectangle,
        _cursor: mouse::Cursor,
    ) -> Vec<Geometry> {
        let mut frame = Frame::new(renderer, bounds.size());
        let w = bounds.width;
        let h = bounds.height;
        let at = |fx: f32, fy: f32| Point::new(w * fx, h * fy);
        let color = self.color;
        let stroke = Stroke::default().with_color(color).with_width(1.8);
        let line = |a: Point, b: Point| Path::line(a, b);
        match self.tool {
            Tool::Select => {
                let pts = [
                    at(0.15, 0.05),
                    at(0.15, 0.85),
                    at(0.37, 0.65),
                    at(0.52, 0.98),
                    at(0.65, 0.92),
                    at(0.50, 0.60),
                    at(0.80, 0.58),
                ];
                let path = polygon(&pts);
                frame.fill(&path, Color { a: 0.25, ..color });
                frame.stroke(&path, stroke);
            }
            Tool::Pen => {
                let path = Path::new(|b| {
                    for i in 0..=16 {
                        let t = i as f32 / 16.0;
                        let p = at(
                            t,
                            0.5 + 0.38 * (t * std::f32::consts::TAU * 0.9).sin() * (1.0 - 0.4 * t),
                        );
                        if i == 0 {
                            b.move_to(p);
                        } else {
                            b.line_to(p);
                        }
                    }
                });
                frame.stroke(&path, stroke);
            }
            Tool::Line => frame.stroke(&line(at(0.05, 0.95), at(0.95, 0.05)), stroke),
            Tool::Dotted => frame.stroke(
                &line(at(0.05, 0.95), at(0.95, 0.05)),
                Stroke {
                    line_dash: LineDash {
                        segments: &[2.4, 2.6],
                        offset: 0,
                    },
                    ..stroke
                },
            ),
            Tool::Arrow => {
                frame.stroke(&line(at(0.05, 0.95), at(0.72, 0.28)), stroke);
                frame.fill(
                    &polygon(&[at(0.95, 0.05), at(0.52, 0.22), at(0.78, 0.48)]),
                    color,
                );
            }
            Tool::Ellipse => frame.stroke(
                &Path::circle(Point::new(w * 0.5, h * 0.5), w * 0.45),
                stroke,
            ),
            Tool::Rect => frame.stroke(
                &Path::rectangle(at(0.08, 0.08), Size::new(w * 0.84, h * 0.84)),
                stroke,
            ),
            Tool::Highlighter => {
                let trace = if self.accent == Color::TRANSPARENT {
                    Color::from_rgb8(255, 225, 0)
                } else {
                    self.accent
                };
                frame.stroke(
                    &line(at(0.05, 0.62), at(0.95, 0.62)),
                    Stroke::default()
                        .with_color(Color { a: 0.55, ..trace })
                        .with_width(h * 0.42),
                );
                frame.stroke(
                    &line(at(0.1, 0.62), at(0.9, 0.62)),
                    Stroke::default().with_color(color).with_width(1.2),
                );
                let body = polygon(&[at(0.3, 0.05), at(0.7, 0.05), at(0.62, 0.38), at(0.38, 0.38)]);
                frame.fill(&body, Color { a: 0.25, ..color });
                frame.stroke(&body, Stroke::default().with_color(color).with_width(1.2));
            }
            Tool::Eraser => {
                let body = polygon(&[
                    at(0.05, 0.62),
                    at(0.55, 0.05),
                    at(0.95, 0.40),
                    at(0.45, 0.97),
                ]);
                frame.stroke(&body, stroke);
                let tip = polygon(&[
                    at(0.05, 0.62),
                    at(0.27, 0.37),
                    at(0.67, 0.72),
                    at(0.45, 0.97),
                ]);
                frame.fill(&tip, Color { a: 0.35, ..color });
            }
        }
        vec![frame.into_geometry()]
    }
}

fn polygon(pts: &[Point]) -> Path {
    Path::new(|b| {
        for (i, p) in pts.iter().enumerate() {
            if i == 0 {
                b.move_to(*p);
            } else {
                b.line_to(*p);
            }
        }
        b.close();
    })
}
