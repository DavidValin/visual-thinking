//! Image libraries: named collections of vector images, persisted as JSON.

use crate::model::{shapes_bbox, Shape, P};
use serde::{Deserialize, Serialize};
use std::path::{Path, PathBuf};

#[derive(Clone, Debug, Serialize, Deserialize)]
pub struct LibraryItem {
    pub id: u64,
    pub name: String,
    /// Shapes normalised so the bounding box starts at (0, 0).
    pub shapes: Vec<Shape>,
    pub width: f32,
    pub height: f32,
}

impl LibraryItem {
    pub fn from_shapes(id: u64, name: impl Into<String>, mut shapes: Vec<Shape>) -> Option<Self> {
        let bbox = shapes_bbox(&shapes)?;
        let d = P::new(-bbox.min.x, -bbox.min.y);
        shapes.iter_mut().for_each(|s| s.translate(d));
        Some(Self {
            id,
            name: name.into(),
            shapes,
            width: bbox.width(),
            height: bbox.height(),
        })
    }

    pub fn matches(&self, query: &str) -> bool {
        let q = query.trim().to_lowercase();
        q.is_empty()
            || q.split_whitespace()
                .all(|w| self.name.to_lowercase().contains(w))
    }
}

#[derive(Clone, Debug, Serialize, Deserialize)]
pub struct Library {
    pub id: u64,
    pub name: String,
    pub items: Vec<LibraryItem>,
}

#[derive(Clone, Debug, Serialize, Deserialize)]
pub struct Libraries {
    pub libraries: Vec<Library>,
    pub next_id: u64,
}

impl Default for Libraries {
    fn default() -> Self {
        Self {
            libraries: vec![Library {
                id: 1,
                name: "Main".into(),
                items: Vec::new(),
            }],
            next_id: 2,
        }
    }
}

impl Libraries {
    pub fn alloc_id(&mut self) -> u64 {
        let id = self.next_id;
        self.next_id += 1;
        id
    }

    pub fn add_library(&mut self, name: impl Into<String>) -> usize {
        let id = self.alloc_id();
        self.libraries.push(Library {
            id,
            name: name.into(),
            items: Vec::new(),
        });
        self.libraries.len() - 1
    }

    pub fn load(path: &Path) -> Result<Self, String> {
        let text = std::fs::read_to_string(path).map_err(|e| e.to_string())?;
        let mut libs: Libraries = serde_json::from_str(&text).map_err(|e| e.to_string())?;
        if libs.libraries.is_empty() {
            let id = libs.alloc_id();
            libs.libraries.push(Library {
                id,
                name: "Main".into(),
                items: Vec::new(),
            });
        }
        // Make sure next_id is above every id we know about (robust to hand edits).
        let max_id = libs
            .libraries
            .iter()
            .flat_map(|l| std::iter::once(l.id).chain(l.items.iter().map(|i| i.id)))
            .max()
            .unwrap_or(0);
        libs.next_id = libs.next_id.max(max_id + 1);
        Ok(libs)
    }

    pub fn save(&self, path: &Path) -> Result<(), String> {
        if let Some(dir) = path.parent() {
            std::fs::create_dir_all(dir).map_err(|e| e.to_string())?;
        }
        let text = serde_json::to_string_pretty(self).map_err(|e| e.to_string())?;
        let tmp = path.with_extension("json.tmp");
        std::fs::write(&tmp, text).map_err(|e| e.to_string())?;
        std::fs::rename(&tmp, path).map_err(|e| e.to_string())
    }
}

/// Where libraries are stored: the platform data directory, or `./` as a fallback.
pub fn libraries_path() -> PathBuf {
    directories::ProjectDirs::from("com", "davidvalin", "VisualThinking")
        .map(|d| d.data_dir().join("libraries.json"))
        .unwrap_or_else(|| PathBuf::from("libraries.json"))
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::model::{Kind, Style};

    #[test]
    fn item_is_normalised_and_searchable() {
        let shapes = vec![Shape {
            id: 7,
            kind: Kind::Line {
                a: P::new(50.0, 50.0),
                b: P::new(150.0, 100.0),
            },
            style: Style::default(),
        }];
        let item = LibraryItem::from_shapes(1, "Blue Box", shapes).unwrap();
        let b = shapes_bbox(&item.shapes).unwrap();
        assert_eq!(b.min, P::new(0.0, 0.0));
        assert!((item.width - 102.0).abs() < 1e-4);
        assert!(item.matches("blue"));
        assert!(item.matches("box blue"));
        assert!(!item.matches("red"));
        assert!(item.matches(""));
    }

    #[test]
    fn roundtrip_json() {
        let dir = std::env::temp_dir().join(format!("vt-test-{}", std::process::id()));
        let path = dir.join("libs.json");
        let mut libs = Libraries::default();
        let i = libs.add_library("Icons");
        let id = libs.alloc_id();
        libs.libraries[i].items.push(
            LibraryItem::from_shapes(
                id,
                "dot",
                vec![Shape {
                    id: 1,
                    kind: Kind::Freehand {
                        points: vec![P::new(1.0, 1.0), P::new(2.0, 2.0)],
                    },
                    style: Style::default(),
                }],
            )
            .unwrap(),
        );
        libs.save(&path).unwrap();
        let back = Libraries::load(&path).unwrap();
        assert_eq!(back.libraries.len(), 2);
        assert_eq!(back.libraries[1].items[0].name, "dot");
        assert!(back.next_id > id);
        let _ = std::fs::remove_dir_all(dir);
    }
}

/// File extension for exported libraries.
pub const LIBRARY_EXT: &str = "vtlib";

/// A library file: one library plus a format marker so other JSON files are
/// rejected with a clear message.
#[derive(Serialize, Deserialize)]
struct LibraryFile {
    format: String,
    library: Library,
}

const LIBRARY_FORMAT: &str = "visual-thinking-library-1";

impl Library {
    pub fn to_json(&self) -> Result<String, String> {
        serde_json::to_string_pretty(&LibraryFile {
            format: LIBRARY_FORMAT.into(),
            library: self.clone(),
        })
        .map_err(|e| e.to_string())
    }

    pub fn from_json(text: &str) -> Result<Library, String> {
        let file: LibraryFile = serde_json::from_str(text)
            .map_err(|e| format!("not a Visual Thinking library file ({e})"))?;
        if file.format != LIBRARY_FORMAT {
            return Err(format!("unsupported library format \"{}\"", file.format));
        }
        Ok(file.library)
    }
}

impl Libraries {
    /// Add an imported library with fresh ids and a unique name. Returns its index.
    pub fn import(&mut self, mut lib: Library) -> usize {
        lib.id = self.alloc_id();
        for item in &mut lib.items {
            item.id = self.alloc_id();
        }
        let base = if lib.name.trim().is_empty() {
            "Imported".to_string()
        } else {
            lib.name.trim().to_string()
        };
        let mut name = base.clone();
        let mut n = 2;
        while self.libraries.iter().any(|l| l.name == name) {
            name = format!("{base} ({n})");
            n += 1;
        }
        lib.name = name;
        self.libraries.push(lib);
        self.libraries.len() - 1
    }
}

#[cfg(test)]
mod import_export_tests {
    use super::*;
    use crate::model::{Kind, Style};

    #[test]
    fn export_then_import_gets_fresh_ids_and_unique_name() {
        let mut libs = Libraries::default();
        let id = libs.alloc_id();
        let item = LibraryItem::from_shapes(
            id,
            "arrow",
            vec![Shape {
                id: 1,
                kind: Kind::Line {
                    a: P::new(0.0, 0.0),
                    b: P::new(10.0, 0.0),
                },
                style: Style::default(),
            }],
        )
        .unwrap();
        libs.libraries[0].items.push(item);
        let json = libs.libraries[0].to_json().unwrap();
        assert!(json.contains("visual-thinking-library-1"));

        let imported = Library::from_json(&json).unwrap();
        let idx = libs.import(imported);
        assert_eq!(idx, 1);
        assert_eq!(
            libs.libraries[1].name, "Main (2)",
            "name must not clash with the existing Main"
        );
        assert_ne!(libs.libraries[1].id, libs.libraries[0].id);
        assert_ne!(libs.libraries[1].items[0].id, libs.libraries[0].items[0].id);
        assert_eq!(libs.libraries[1].items[0].name, "arrow");

        assert!(Library::from_json("{\"foo\": 1}").is_err());
        assert!(Library::from_json(
            "{\"format\":\"other\",\"library\":{\"id\":1,\"name\":\"x\",\"items\":[]}}"
        )
        .is_err());
    }
}
