#![cfg_attr(not(debug_assertions), windows_subsystem = "windows")]

mod app;
mod export;
mod library;
mod model;
#[cfg(test)]
mod preview;
mod render;
mod settings;

/// The window icon, decoded from the bundled PNG.
fn app_icon() -> Option<egui::IconData> {
    let pixmap = tiny_skia::Pixmap::decode_png(include_bytes!("../assets/icon.png")).ok()?;
    let rgba = pixmap
        .pixels()
        .iter()
        .flat_map(|p| {
            let c = p.demultiply();
            [c.red(), c.green(), c.blue(), c.alpha()]
        })
        .collect();
    Some(egui::IconData {
        rgba,
        width: pixmap.width(),
        height: pixmap.height(),
    })
}

fn main() -> eframe::Result {
    let mut viewport = egui::ViewportBuilder::default().with_title("Visual Thinking");
    if let Some(icon) = app_icon() {
        viewport = viewport.with_icon(std::sync::Arc::new(icon));
    }
    let options = eframe::NativeOptions {
        viewport: viewport
            .with_inner_size([1280.0, 820.0])
            .with_min_inner_size([800.0, 500.0]),
        ..Default::default()
    };
    eframe::run_native(
        "Visual Thinking",
        options,
        Box::new(|cc| Ok(Box::new(app::App::new(cc)))),
    )
}
