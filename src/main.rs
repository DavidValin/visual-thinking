#![cfg_attr(not(debug_assertions), windows_subsystem = "windows")]

mod app;
mod canvas_view;
mod export;
mod library;
mod model;
mod render;
mod settings;
#[cfg(test)]
mod ui_tests;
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

const USAGE: &str = "\
visual-thinking [OPTIONS]

Options:
  --software          Render with the tiny-skia software renderer instead of the GPU (wgpu).
                      Same as setting ICED_BACKEND=tiny-skia.
  --gpu               Render with the GPU (wgpu) even in builds that default to software.
                      Same as setting ICED_BACKEND=wgpu.
  --gl                Make the GPU renderer use OpenGL instead of Vulkan/Metal/DX12.
                      Same as setting WGPU_BACKEND=gl.
  --no-antialiasing   Disable multisample antialiasing of canvas geometry.
                      Same as setting VT_ANTIALIASING=0.
  -h, --help          Print this help and exit.

Use these if the canvas stays blank or the tool icons are missing on a machine
with a problematic graphics driver.
";

/// Whether this build defaults to the software renderer (cargo feature
/// `software-renderer`; the binaries published by the release workflow are
/// built without it and use the GPU unless `--software` is passed).
const SOFTWARE_DEFAULT: bool = cfg!(feature = "software-renderer");

/// Whether the tiny-skia software renderer is in use (`--software`, the
/// `software-renderer` feature, or `ICED_BACKEND=tiny-skia`). Decided once,
/// after the command line has been parsed.
///
/// The view uses it to skip drop shadows: iced 0.14's tiny-skia backend
/// paints a quad's shadow without clipping it to the damaged region and
/// without counting the shadow in that region, so every partial redraw
/// (e.g. hovering a menu item) stacks another translucent black layer over
/// the popup until it is solid black (iced-rs/iced#2339, fixed upstream
/// after 0.14.1).
pub fn software_renderer() -> bool {
    static SOFTWARE: std::sync::OnceLock<bool> = std::sync::OnceLock::new();
    *SOFTWARE.get_or_init(|| {
        matches!(
            std::env::var("ICED_BACKEND").as_deref(),
            Ok("tiny-skia") | Ok("tiny_skia")
        )
    })
}

/// Renderer options taken from the command line and environment.
struct Options {
    antialiasing: bool,
}

fn parse_options() -> Options {
    let mut antialiasing = !matches!(
        std::env::var("VT_ANTIALIASING").as_deref(),
        Ok("0") | Ok("false") | Ok("off")
    );
    if SOFTWARE_DEFAULT && std::env::var_os("ICED_BACKEND").is_none() {
        std::env::set_var("ICED_BACKEND", "tiny-skia");
    }
    for arg in std::env::args().skip(1) {
        match arg.as_str() {
            "--software" => std::env::set_var("ICED_BACKEND", "tiny-skia"),
            "--gpu" => std::env::set_var("ICED_BACKEND", "wgpu"),
            "--gl" => std::env::set_var("WGPU_BACKEND", "gl"),
            "--no-antialiasing" => antialiasing = false,
            "-h" | "--help" => {
                print!("{USAGE}");
                std::process::exit(0);
            }
            other => {
                eprintln!("visual-thinking: unknown option `{other}`\n\n{USAGE}");
                std::process::exit(2);
            }
        }
    }
    Options { antialiasing }
}

fn main() -> iced::Result {
    let options = parse_options();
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
        .antialiasing(options.antialiasing)
        .run()
}
