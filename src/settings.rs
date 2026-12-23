//! User preferences, persisted as JSON in the platform configuration directory.

use crate::model::{Cap, Color, Style};
use serde::{Deserialize, Serialize};
use std::path::{Path, PathBuf};

#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Deserialize, Default)]
pub enum CursorMode {
    /// A single black dot follows the pointer while a drawing tool is active.
    #[default]
    Dot,
    /// The system crosshair cursor.
    Crosshair,
    /// No cursor at all over the canvas while drawing.
    Hidden,
}

impl CursorMode {
    pub const ALL: [CursorMode; 3] = [CursorMode::Dot, CursorMode::Crosshair, CursorMode::Hidden];

    pub fn label(self) -> &'static str {
        match self {
            CursorMode::Dot => "Black dot",
            CursorMode::Crosshair => "System crosshair",
            CursorMode::Hidden => "Hidden",
        }
    }
}

/// One highlighter pen: a fat translucent marker.
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
#[serde(default)]
pub struct HighlighterPen {
    pub name: String,
    pub color: Color,
    /// 0.0 (invisible) .. 1.0 (opaque).
    pub opacity: f32,
    /// Stroke width in canvas units.
    pub width: f32,
}

impl Default for HighlighterPen {
    fn default() -> Self {
        Self {
            name: "Yellow".into(),
            color: Color::rgb(255, 225, 0),
            opacity: 0.4,
            width: 18.0,
        }
    }
}

impl HighlighterPen {
    pub fn new(name: &str, color: Color) -> Self {
        Self {
            name: name.into(),
            color,
            ..Default::default()
        }
    }

    /// The shape style this pen draws with.
    pub fn style(&self) -> Style {
        let a = (self.opacity.clamp(0.02, 1.0) * 255.0).round() as u8;
        Style {
            color: Color::rgba(self.color.r, self.color.g, self.color.b, a),
            width: self.width.max(1.0),
            fill: None,
            cap: Cap::Butt,
        }
    }
}

pub fn default_highlighters() -> Vec<HighlighterPen> {
    vec![
        HighlighterPen::new("Yellow", Color::rgb(255, 225, 0)),
        HighlighterPen::new("Green", Color::rgb(90, 220, 90)),
        HighlighterPen::new("Red", Color::rgb(255, 70, 70)),
        HighlighterPen::new("Gray", Color::rgb(140, 140, 140)),
        HighlighterPen::new("Black", Color::rgb(20, 20, 20)),
    ]
}

#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Deserialize, Default)]
pub enum EraserMode {
    /// Rub over strokes to erase just the parts you touch; other shapes are
    /// removed whole when their outline is touched.
    #[default]
    Stroke,
    /// Anything touched is removed whole.
    Shape,
    /// Drag a box; everything fully inside is removed.
    Area,
}

impl EraserMode {
    pub const ALL: [EraserMode; 3] = [EraserMode::Stroke, EraserMode::Shape, EraserMode::Area];

    pub fn label(self) -> &'static str {
        match self {
            EraserMode::Stroke => "Stroke eraser",
            EraserMode::Shape => "Shape eraser",
            EraserMode::Area => "Area eraser",
        }
    }

    pub fn description(self) -> &'static str {
        match self {
            EraserMode::Stroke => "Rub to erase parts of pen and highlighter strokes",
            EraserMode::Shape => "Click or rub to remove whole shapes",
            EraserMode::Area => "Drag a box to remove everything inside it",
        }
    }
}

#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
#[serde(default)]
pub struct Settings {
    pub cursor: CursorMode,
    /// Radius of the dot cursor, in screen pixels.
    pub cursor_dot_size: f32,
    pub show_grid: bool,
    pub png_scale: f32,
    pub highlighters: Vec<HighlighterPen>,
    pub active_highlighter: usize,
    pub eraser_mode: EraserMode,
    /// Eraser radius in canvas units.
    pub eraser_radius: f32,
}

impl Default for Settings {
    fn default() -> Self {
        Self {
            cursor: CursorMode::Dot,
            cursor_dot_size: 3.0,
            show_grid: true,
            png_scale: 2.0,
            highlighters: default_highlighters(),
            active_highlighter: 0,
            eraser_mode: EraserMode::Stroke,
            eraser_radius: 12.0,
        }
    }
}

impl Settings {
    /// The pen currently selected in the highlighter dropdown.
    pub fn active_pen(&self) -> HighlighterPen {
        if self.highlighters.is_empty() {
            return HighlighterPen::default();
        }
        self.highlighters[self.active_highlighter.min(self.highlighters.len() - 1)].clone()
    }
}

impl Settings {
    /// Load settings; missing or unreadable files yield the defaults.
    pub fn load(path: &Path) -> Self {
        std::fs::read_to_string(path)
            .ok()
            .and_then(|t| serde_json::from_str(&t).ok())
            .unwrap_or_default()
    }

    pub fn save(&self, path: &Path) -> Result<(), String> {
        if let Some(dir) = path.parent() {
            std::fs::create_dir_all(dir).map_err(|e| e.to_string())?;
        }
        let text = serde_json::to_string_pretty(self).map_err(|e| e.to_string())?;
        std::fs::write(path, text).map_err(|e| e.to_string())
    }
}

/// Per-user settings file:
/// Linux `~/.config/visualthinking/settings.json`,
/// macOS `~/Library/Application Support/com.davidvalin.VisualThinking/settings.json`,
/// Windows `%APPDATA%\davidvalin\VisualThinking\config\settings.json`.
pub fn settings_path() -> PathBuf {
    directories::ProjectDirs::from("com", "davidvalin", "VisualThinking")
        .map(|d| d.config_dir().join("settings.json"))
        .unwrap_or_else(|| PathBuf::from("settings.json"))
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn roundtrip_and_defaults() {
        let dir = std::env::temp_dir().join(format!("vt-settings-{}", std::process::id()));
        let path = dir.join("settings.json");
        assert_eq!(Settings::load(&path), Settings::default());
        let s = Settings {
            cursor: CursorMode::Hidden,
            show_grid: false,
            ..Settings::default()
        };
        s.save(&path).unwrap();
        assert_eq!(Settings::load(&path), s);
        // Unknown / missing fields fall back to defaults instead of failing.
        std::fs::write(&path, r#"{"cursor":"Crosshair","future_field":1}"#).unwrap();
        let loaded = Settings::load(&path);
        assert_eq!(loaded.cursor, CursorMode::Crosshair);
        assert!(loaded.show_grid);
        assert_eq!(loaded.highlighters.len(), 5);
        assert_eq!(loaded.highlighters[4].name, "Black");
        assert_eq!(loaded.active_pen().style().color.a, 102);
        let _ = std::fs::remove_dir_all(dir);
    }
}
