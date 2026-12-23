//! Headless end-to-end tests: drive the real widget tree with `iced_test`,
//! feed it raw mouse events, route the published messages through
//! `App::update`, and inspect what the software renderer actually paints.
//!
//! Set `VT_UI_SNAPSHOT_DIR=/some/dir` to also save the rendered PNGs.

use crate::app::{global_event, App, Message, Tool};
use crate::model::Kind;
use crate::view;
use iced::{mouse, Event, Point, Settings, Size, Theme};
use iced_test::Simulator;
use std::path::PathBuf;

const WIN: Size = Size::new(1280.0, 820.0);
const SCALE: u32 = 2; // iced_test renders snapshots at 2x.

fn app() -> App {
    std::env::set_var("ICED_TEST_BACKEND", "tiny-skia");
    let dir = std::env::temp_dir().join(format!(
        "vt-ui-test-{}-{:?}",
        std::process::id(),
        std::thread::current().id()
    ));
    let _ = std::fs::create_dir_all(&dir);
    App::with_paths(dir.join("libraries.json"), dir.join("settings.json"))
}

fn simulator(app: &App) -> Simulator<'_, Message> {
    Simulator::with_size(Settings::default(), WIN, view::view(app))
}

fn moved(p: Point) -> Event {
    Event::Mouse(mouse::Event::CursorMoved { position: p })
}

/// Apply the simulator's messages (plus what the global event subscription
/// would have produced) to the app, in order.
fn apply(app: &mut App, msgs: Vec<Message>, raw: &[Event]) {
    for m in msgs {
        let _ = app.update(m);
    }
    for ev in raw {
        if let Some(m) = global_event(
            ev.clone(),
            iced::event::Status::Ignored,
            iced::window::Id::unique(),
        ) {
            let _ = app.update(m);
        }
    }
}

/// Render the current view and return the pixmap.
fn snapshot(app: &App, name: &str) -> tiny_skia::Pixmap {
    let mut sim = simulator(app);
    let snap = sim.snapshot(&Theme::Light).expect("snapshot");
    let dir = std::env::var_os("VT_UI_SNAPSHOT_DIR")
        .map(PathBuf::from)
        .unwrap_or_else(std::env::temp_dir);
    let _ = std::fs::create_dir_all(&dir);
    // `matches_image` writes `<name>-<renderer>.png` when the file is missing.
    let path = dir.join(format!("{name}-tiny-skia.png"));
    let _ = std::fs::remove_file(&path);
    assert!(snap
        .matches_image(dir.join(format!("{name}.png")))
        .expect("write snapshot"));
    let pm = tiny_skia::Pixmap::load_png(&path).expect("decode snapshot");
    if std::env::var_os("VT_UI_SNAPSHOT_DIR").is_none() {
        let _ = std::fs::remove_file(&path);
    }
    pm
}

fn pixel(pm: &tiny_skia::Pixmap, x: f32, y: f32) -> (u8, u8, u8) {
    let p = pm
        .pixel((x as u32) * SCALE, (y as u32) * SCALE)
        .expect("pixel inside snapshot");
    (p.red(), p.green(), p.blue())
}

fn is_dark((r, g, b): (u8, u8, u8)) -> bool {
    (r as u32 + g as u32 + b as u32) < 3 * 110
}

#[test]
fn tool_icons_are_painted() {
    let app = app();
    let pm = snapshot(&app, "ui-initial");
    // The tool strip sits right of the 260px library panel, below the 30px
    // menu bar. Sample its background in the gap before the first button and
    // then require every 36px-wide tool slot to contain pixels that differ
    // from it (an icon, or the active button's highlight).
    let strip_y = 30.0 + 7.0;
    let bg = pixel(&pm, 262.0, strip_y);
    let differs = |p: (u8, u8, u8)| {
        (p.0 as i32 - bg.0 as i32).abs() > 40
            || (p.1 as i32 - bg.1 as i32).abs() > 40
            || (p.2 as i32 - bg.2 as i32).abs() > 40
    };
    let mut painted_slots = 0;
    for i in 0..Tool::ALL.len() {
        let x0 = 264.0 + i as f32 * 35.5;
        let mut n = 0;
        for y in 0..32 {
            for x in 0..32 {
                if differs(pixel(&pm, x0 + x as f32, strip_y + y as f32)) {
                    n += 1;
                }
            }
        }
        if n > 15 {
            painted_slots += 1;
        }
    }
    assert!(
        painted_slots >= Tool::ALL.len() - 1,
        "only {painted_slots} of {} tool slots show an icon",
        Tool::ALL.len()
    );
}

#[test]
fn pen_drag_draws_a_visible_stroke() {
    let mut app = app();
    let _ = app.update(Message::SelectTool(Tool::Pen));

    // Canvas starts at x=260, y=30+46=76 in window coordinates.
    let from = Point::new(600.0, 400.0);
    let to = Point::new(900.0, 400.0);

    let mut raw = Vec::new();
    let mut sim = simulator(&app);
    sim.point_at(from);
    let ev = vec![
        moved(from),
        Event::Mouse(mouse::Event::ButtonPressed(mouse::Button::Left)),
    ];
    let statuses = sim.simulate(ev.clone());
    raw.extend(ev);
    assert_eq!(
        statuses[1],
        iced::event::Status::Captured,
        "the canvas must capture the press"
    );
    for i in 1..=10 {
        let t = i as f32 / 10.0;
        let p = Point::new(from.x + (to.x - from.x) * t, from.y);
        sim.point_at(p);
        let ev = vec![moved(p)];
        sim.simulate(ev.clone());
        raw.extend(ev);
    }
    let ev = vec![Event::Mouse(mouse::Event::ButtonReleased(
        mouse::Button::Left,
    ))];
    sim.simulate(ev.clone());
    raw.extend(ev);
    let msgs: Vec<Message> = sim.into_messages().collect();
    apply(&mut app, msgs, &raw);

    assert_eq!(app.shapes.len(), 1, "one freehand stroke expected");
    match &app.shapes[0].kind {
        Kind::Freehand { points } => assert!(points.len() >= 5, "{} points", points.len()),
        other => panic!("unexpected shape {other:?}"),
    }

    // The stroke must actually be painted: sample along the dragged line.
    let pm = snapshot(&app, "ui-after-pen");
    let mut hits = 0;
    for i in 0..=20 {
        let x = from.x + (to.x - from.x) * i as f32 / 20.0;
        if (-3..=3).any(|dy| is_dark(pixel(&pm, x, from.y + dy as f32))) {
            hits += 1;
        }
    }
    assert!(
        hits >= 18,
        "only {hits}/21 samples along the stroke are dark"
    );
    // And the canvas background stays white away from it.
    assert!(!is_dark(pixel(&pm, 700.0, 600.0)));
}

#[test]
fn touch_drag_draws_a_stroke() {
    use iced::touch::{self, Finger};
    let mut app = app();
    let _ = app.update(Message::SelectTool(Tool::Pen));
    let id = Finger(7);
    let from = Point::new(600.0, 300.0);
    let to = Point::new(600.0, 500.0);

    let mut sim = simulator(&app);
    // A touch screen reports no mouse cursor at all.
    let statuses = sim.simulate([Event::Touch(touch::Event::FingerPressed {
        id,
        position: from,
    })]);
    assert_eq!(statuses[0], iced::event::Status::Captured);
    for i in 1..=10 {
        let t = i as f32 / 10.0;
        let position = Point::new(from.x, from.y + (to.y - from.y) * t);
        sim.simulate([Event::Touch(touch::Event::FingerMoved { id, position })]);
    }
    // A second finger elsewhere must not disturb the stroke.
    sim.simulate([Event::Touch(touch::Event::FingerPressed {
        id: Finger(8),
        position: Point::new(900.0, 700.0),
    })]);
    sim.simulate([Event::Touch(touch::Event::FingerLifted {
        id,
        position: to,
    })]);
    let msgs: Vec<Message> = sim.into_messages().collect();
    apply(&mut app, msgs, &[]);

    assert_eq!(app.shapes.len(), 1, "one freehand stroke expected");
    let pm = snapshot(&app, "ui-after-touch");
    let mut hits = 0;
    for i in 0..=20 {
        let y = from.y + (to.y - from.y) * i as f32 / 20.0;
        if (-3..=3).any(|dx| is_dark(pixel(&pm, from.x + dx as f32, y))) {
            hits += 1;
        }
    }
    assert!(
        hits >= 18,
        "only {hits}/21 samples along the stroke are dark"
    );
}
