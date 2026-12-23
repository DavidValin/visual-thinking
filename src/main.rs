#![cfg_attr(not(debug_assertions), windows_subsystem = "windows")]

mod app;
mod canvas_view;
mod export;
mod library;
mod model;
mod render;
mod settings;
mod view;

use iced::{window, Size};

/// The window icon, decoded from the bundled PNG.
fn app_icon() -> Option<window::Icon> {
    let pixmap = tiny_skia::Pixmap::decode_png(include_bytes!("../assets/icon.png")).ok()?;
    let rgba: Vec<u8> = pixmap
        .pixels()
        .iter()
        .flat_map(|p| {
            let c = p.demultiply();
            [c.red(), c.green(), c.blue(), c.alpha()]
        })
        .collect();
    window::icon::from_rgba(rgba, pixmap.width(), pixmap.height()).ok()
}

fn main() -> iced::Result {
    iced::application(app::App::new, app::App::update, view::view)
        .title(app::App::title)
        .subscription(app::App::subscription)
        .theme(|_: &app::App| iced::Theme::Light)
        .window(window::Settings {
            size: Size::new(1280.0, 820.0),
            min_size: Some(Size::new(800.0, 500.0)),
            icon: app_icon(),
            ..Default::default()
        })
        .antialiasing(true)
        .run()
}
