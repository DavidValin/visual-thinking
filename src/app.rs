//! The eframe application: menus, tool strip, canvas and library panel.

use crate::export;
use crate::library::{libraries_path, Libraries, Library, LibraryItem, LIBRARY_EXT};
use crate::model::{erase_polyline, shapes_bbox, BBox, Color, Kind, Shape, Style, P};
use crate::render::{render_shape, render_shapes, EguiRenderer, Transform};
use crate::settings::{default_highlighters, settings_path, CursorMode, EraserMode, Settings};
use egui::{
    Align, Align2, Color32, CursorIcon, Key, KeyboardShortcut, Modifiers, PointerButton, Pos2,
    Rect, Sense, Stroke, Ui, Vec2,
};
use serde::{Deserialize, Serialize};
use std::collections::HashSet;
use std::path::PathBuf;
use std::time::Instant;

const MAX_UNDO: usize = 100;
const GRID_STEP: f32 = 32.0;
const MIN_ZOOM: f32 = 0.1;
const MAX_ZOOM: f32 = 8.0;
const DOC_EXT: &str = "vthink";

#[derive(Clone, Copy, PartialEq, Eq, Debug)]
pub enum Tool {
    Select,
    Pen,
    Highlighter,
    Line,
    Dotted,
    Arrow,
    Ellipse,
    Rect,
    Eraser,
}

impl Tool {
    const ALL: [Tool; 9] = [
        Tool::Select,
        Tool::Pen,
        Tool::Highlighter,
        Tool::Line,
        Tool::Dotted,
        Tool::Arrow,
        Tool::Ellipse,
        Tool::Rect,
        Tool::Eraser,
    ];

    fn name(self) -> &'static str {
        match self {
            Tool::Select => "Select / move",
            Tool::Pen => "Freehand pen",
            Tool::Highlighter => "Highlighter",
            Tool::Line => "Line",
            Tool::Dotted => "Dotted line",
            Tool::Arrow => "Arrow",
            Tool::Ellipse => "Circle / ellipse",
            Tool::Rect => "Square / rectangle",
            Tool::Eraser => "Eraser",
        }
    }

    fn hotkey(self) -> Key {
        match self {
            Tool::Select => Key::V,
            Tool::Pen => Key::P,
            Tool::Highlighter => Key::H,
            Tool::Line => Key::L,
            Tool::Dotted => Key::D,
            Tool::Arrow => Key::A,
            Tool::Ellipse => Key::O,
            Tool::Rect => Key::R,
            Tool::Eraser => Key::E,
        }
    }

    fn hint(self) -> &'static str {
        match self {
            Tool::Select => "Click to select, drag to move, Shift+drag a selected shape to resize, drag on empty space to box-select.",
            Tool::Pen => "Drag to draw freehand. Click for a dot.",
            Tool::Highlighter => "Drag to highlight. Hover the tool for the pen list; edit pens in Settings.",
            Tool::Line | Tool::Dotted | Tool::Arrow => "Drag from start to end. Hold Shift to snap to 45°.",
            Tool::Ellipse => "Drag a bounding box. Hold Shift for a perfect circle.",
            Tool::Rect => "Drag a bounding box. Hold Shift for a square.",
            Tool::Eraser => "Rub over shapes to erase. Hover the tool for the eraser types.",
        }
    }

    /// Tools whose button shows a dropdown of variants.
    fn has_dropdown(self) -> bool {
        matches!(self, Tool::Highlighter | Tool::Eraser)
    }
}

enum Drag {
    Drawing(Shape),
    Moving {
        last: P,
    },
    /// Uniform scaling of the selection about `anchor`; `original` holds the
    /// selected shapes as they were when the drag started.
    Scaling {
        anchor: P,
        start_dist: f32,
        original: Vec<Shape>,
    },
    Rubber {
        start: P,
        current: P,
    },
    Erasing {
        last: P,
    },
    EraseArea {
        start: P,
        current: P,
    },
}

#[derive(Clone, Copy, PartialEq, Eq)]
enum Pending {
    New,
    Open,
}

enum Dialog {
    AddToLibrary { name: String, lib: usize },
    NewLibrary { name: String },
    RenameLibrary { lib: usize, name: String },
    RenameItem { lib: usize, id: u64, name: String },
    DeleteLibrary { lib: usize },
    About,
    Confirm { message: String, pending: Pending },
}

enum LibAction {
    Insert(usize, u64),
    StartDrag(usize, u64),
    Rename(usize, u64),
    Delete(usize, u64),
}

#[derive(Serialize, Deserialize, Default)]
struct Document {
    shapes: Vec<Shape>,
    next_id: u64,
}

pub struct App {
    shapes: Vec<Shape>,
    next_id: u64,
    undo: Vec<Vec<Shape>>,
    redo: Vec<Vec<Shape>>,
    dirty: bool,
    doc_path: Option<PathBuf>,
    last_title: String,

    tool: Tool,
    stroke_color: Color,
    stroke_width: f32,
    fill_enabled: bool,
    fill_color: Color,

    selection: HashSet<u64>,
    drag: Option<Drag>,
    /// Screen offset of the world origin, relative to the canvas top-left.
    pan: Vec2,
    zoom: f32,
    canvas_rect: Rect,

    libs: Libraries,
    libs_path: PathBuf,
    current_lib: usize,
    search: String,
    lib_drag: Option<(usize, u64)>,

    dialog: Option<Dialog>,
    dialog_fresh: bool,
    status: Option<(String, Instant, bool)>,
    /// True while a colour/width edit is in progress, so it costs one undo step.
    style_undo_pushed: bool,

    settings: Settings,
    settings_path: PathBuf,
    /// The "Settings" popup window (opened from the tool strip).
    settings_open: bool,
    /// Where to place the Settings window the first time it opens.
    settings_anchor: Option<Pos2>,
    /// One undo step per erase gesture.
    erase_undo_pushed: bool,
    /// Copy of the settings as last written to disk, to detect changes.
    saved_settings: Settings,
}

impl App {
    pub fn new(cc: &eframe::CreationContext<'_>) -> Self {
        Self::with_context(&cc.egui_ctx, libraries_path(), settings_path())
    }

    /// Build the app for a given egui context; `libs_path` is where libraries are persisted.
    pub fn with_context(ctx: &egui::Context, libs_path: PathBuf, settings_path: PathBuf) -> Self {
        ctx.set_visuals(egui::Visuals::light());
        let settings = Settings::load(&settings_path);
        let (libs, status) = match Libraries::load(&libs_path) {
            Ok(l) => (l, None),
            Err(_) if !libs_path.exists() => (Libraries::default(), None),
            Err(e) => (
                Libraries::default(),
                Some((
                    format!("Could not read libraries: {e}"),
                    Instant::now(),
                    true,
                )),
            ),
        };
        Self {
            shapes: Vec::new(),
            next_id: 1,
            undo: Vec::new(),
            redo: Vec::new(),
            dirty: false,
            doc_path: None,
            last_title: String::new(),
            tool: Tool::Pen,
            stroke_color: Color::BLACK,
            stroke_width: 2.5,
            fill_enabled: false,
            fill_color: Color::rgba(120, 170, 255, 90),
            selection: HashSet::new(),
            drag: None,
            pan: Vec2::new(40.0, 40.0),
            zoom: 1.0,
            canvas_rect: Rect::NOTHING,
            libs,
            libs_path,
            current_lib: 0,
            search: String::new(),
            lib_drag: None,
            dialog: None,
            dialog_fresh: false,
            status,
            style_undo_pushed: false,
            saved_settings: settings.clone(),
            settings,
            settings_path,
            settings_open: false,
            settings_anchor: None,
            erase_undo_pushed: false,
        }
    }

    // ------------------------------------------------------------ helpers --

    fn alloc_id(&mut self) -> u64 {
        let id = self.next_id;
        self.next_id += 1;
        id
    }

    fn transform(&self) -> Transform {
        Transform {
            origin: self.canvas_rect.min + self.pan,
            zoom: self.zoom,
        }
    }

    fn current_style(&self, tool: Tool) -> Style {
        if tool == Tool::Highlighter {
            return self.settings.active_pen().style();
        }
        let fill = match tool {
            Tool::Rect | Tool::Ellipse if self.fill_enabled => Some(self.fill_color),
            _ => None,
        };
        Style {
            color: self.stroke_color,
            width: self.stroke_width,
            fill,
            ..Style::default()
        }
    }

    fn set_status(&mut self, msg: impl Into<String>, is_error: bool) {
        self.status = Some((msg.into(), Instant::now(), is_error));
    }

    fn push_undo(&mut self) {
        self.undo.push(self.shapes.clone());
        if self.undo.len() > MAX_UNDO {
            self.undo.remove(0);
        }
        self.redo.clear();
        self.dirty = true;
    }

    fn undo(&mut self) {
        if let Some(prev) = self.undo.pop() {
            let cur = std::mem::replace(&mut self.shapes, prev);
            self.redo.push(cur);
            self.prune_selection();
            self.dirty = true;
        }
    }

    fn redo(&mut self) {
        if let Some(next) = self.redo.pop() {
            let cur = std::mem::replace(&mut self.shapes, next);
            self.undo.push(cur);
            self.prune_selection();
            self.dirty = true;
        }
    }

    fn prune_selection(&mut self) {
        let ids: HashSet<u64> = self.shapes.iter().map(|s| s.id).collect();
        self.selection.retain(|id| ids.contains(id));
    }

    fn hit_test(&self, p: P, tol: f32) -> Option<u64> {
        self.shapes
            .iter()
            .rev()
            .find(|s| s.hit(p, tol))
            .map(|s| s.id)
    }

    fn selected_shapes(&self) -> Vec<Shape> {
        self.shapes
            .iter()
            .filter(|s| self.selection.contains(&s.id))
            .cloned()
            .collect()
    }

    fn assign_fresh_ids(&mut self, shapes: &mut [Shape]) {
        for s in shapes.iter_mut() {
            s.id = self.alloc_id();
            if let Kind::Group { shapes } = &mut s.kind {
                let mut inner = std::mem::take(shapes);
                self.assign_fresh_ids(&mut inner);
                *shapes = inner;
            }
        }
    }

    fn delete_selection(&mut self) {
        if self.selection.is_empty() {
            return;
        }
        self.push_undo();
        let sel = std::mem::take(&mut self.selection);
        self.shapes.retain(|s| !sel.contains(&s.id));
    }

    fn duplicate_selection(&mut self) {
        if self.selection.is_empty() {
            return;
        }
        self.push_undo();
        let mut clones = self.selected_shapes();
        self.assign_fresh_ids(&mut clones);
        clones
            .iter_mut()
            .for_each(|s| s.translate(P::new(16.0, 16.0)));
        self.selection = clones.iter().map(|s| s.id).collect();
        self.shapes.extend(clones);
    }

    fn group_selection(&mut self) {
        if self.selection.len() < 2 {
            return;
        }
        self.push_undo();
        let first_idx = self
            .shapes
            .iter()
            .position(|s| self.selection.contains(&s.id))
            .unwrap_or(0);
        let children = self.selected_shapes();
        let sel = std::mem::take(&mut self.selection);
        self.shapes.retain(|s| !sel.contains(&s.id));
        let gid = self.alloc_id();
        let group = Shape {
            id: gid,
            kind: Kind::Group { shapes: children },
            style: Style::default(),
        };
        let idx = first_idx.min(self.shapes.len());
        self.shapes.insert(idx, group);
        self.selection.insert(gid);
    }

    fn ungroup_selection(&mut self) {
        let has_group = self
            .shapes
            .iter()
            .any(|s| self.selection.contains(&s.id) && matches!(s.kind, Kind::Group { .. }));
        if !has_group {
            return;
        }
        self.push_undo();
        let mut out = Vec::with_capacity(self.shapes.len());
        let mut new_sel = HashSet::new();
        let shapes = std::mem::take(&mut self.shapes);
        for s in shapes {
            match s.kind {
                Kind::Group { shapes } if self.selection.contains(&s.id) => {
                    for c in shapes {
                        new_sel.insert(c.id);
                        out.push(c);
                    }
                }
                _ => {
                    if self.selection.contains(&s.id) {
                        new_sel.insert(s.id);
                    }
                    out.push(s)
                }
            }
        }
        self.shapes = out;
        self.selection = new_sel;
    }

    fn select_all(&mut self) {
        self.selection = self.shapes.iter().map(|s| s.id).collect();
    }

    fn reset_view(&mut self) {
        self.zoom = 1.0;
        self.pan = Vec2::new(40.0, 40.0);
    }

    fn zoom_to_fit(&mut self) {
        let Some(bb) = shapes_bbox(&self.shapes) else {
            self.reset_view();
            return;
        };
        let bb = bb.expand(40.0);
        let size = self.canvas_rect.size();
        if size.x <= 0.0 || size.y <= 0.0 {
            return;
        }
        let zoom = (size.x / bb.width().max(1.0))
            .min(size.y / bb.height().max(1.0))
            .clamp(MIN_ZOOM, 4.0);
        let c = bb.center();
        self.zoom = zoom;
        self.pan = Vec2::new(size.x * 0.5 - c.x * zoom, size.y * 0.5 - c.y * zoom);
    }

    fn zoom_by(&mut self, factor: f32, anchor: Pos2) {
        let new_zoom = (self.zoom * factor).clamp(MIN_ZOOM, MAX_ZOOM);
        let origin = self.canvas_rect.min + self.pan;
        let new_origin = anchor - (anchor - origin) * (new_zoom / self.zoom);
        self.pan = new_origin - self.canvas_rect.min;
        self.zoom = new_zoom;
    }

    fn visible_center_world(&self) -> P {
        self.transform().to_world(self.canvas_rect.center())
    }

    // ----------------------------------------------------------- library --

    fn save_libs(&mut self) {
        if let Err(e) = self.libs.save(&self.libs_path) {
            self.set_status(format!("Could not save libraries: {e}"), true);
        }
    }

    fn add_selection_to_library(&mut self, name: String, lib: usize) {
        let shapes = self.selected_shapes();
        if shapes.is_empty() || lib >= self.libs.libraries.len() {
            return;
        }
        let name = if name.trim().is_empty() {
            format!("Image {}", self.libs.libraries[lib].items.len() + 1)
        } else {
            name.trim().to_string()
        };
        let id = self.libs.alloc_id();
        if let Some(item) = LibraryItem::from_shapes(id, name.clone(), shapes) {
            self.libs.libraries[lib].items.push(item);
            self.current_lib = lib;
            self.save_libs();
            self.set_status(
                format!(
                    "Added \"{}\" to library \"{}\"",
                    name, self.libs.libraries[lib].name
                ),
                false,
            );
        }
    }

    fn insert_library_item(&mut self, lib: usize, id: u64, center: P) {
        let Some(item) = self
            .libs
            .libraries
            .get(lib)
            .and_then(|l| l.items.iter().find(|i| i.id == id))
            .cloned()
        else {
            return;
        };
        let mut shapes = item.shapes.clone();
        self.assign_fresh_ids(&mut shapes);
        let d = P::new(center.x - item.width * 0.5, center.y - item.height * 0.5);
        shapes.iter_mut().for_each(|s| s.translate(d));
        self.push_undo();
        let gid = self.alloc_id();
        self.shapes.push(Shape {
            id: gid,
            kind: Kind::Group { shapes },
            style: Style::default(),
        });
        self.selection.clear();
        self.selection.insert(gid);
        self.tool = Tool::Select;
    }

    // ---------------------------------------------------------- document --

    fn doc_name(&self) -> String {
        self.doc_path
            .as_ref()
            .and_then(|p| p.file_stem().map(|s| s.to_string_lossy().to_string()))
            .unwrap_or_else(|| "Untitled".into())
    }

    fn new_document(&mut self) {
        self.shapes.clear();
        self.undo.clear();
        self.redo.clear();
        self.selection.clear();
        self.drag = None;
        self.next_id = 1;
        self.doc_path = None;
        self.dirty = false;
        self.reset_view();
    }

    fn request(&mut self, pending: Pending) {
        if self.dirty {
            let what = match pending {
                Pending::New => "start a new canvas",
                Pending::Open => "open another file",
            };
            self.open_dialog(Dialog::Confirm {
                message: format!("The canvas has unsaved changes. Discard them and {what}?"),
                pending,
            });
        } else {
            self.run_pending(pending);
        }
    }

    fn run_pending(&mut self, pending: Pending) {
        match pending {
            Pending::New => self.new_document(),
            Pending::Open => self.open_document(),
        }
    }

    fn open_document(&mut self) {
        let Some(path) = rfd::FileDialog::new()
            .add_filter("Visual Thinking canvas", &[DOC_EXT])
            .pick_file()
        else {
            return;
        };
        match std::fs::read_to_string(&path)
            .map_err(|e| e.to_string())
            .and_then(|t| serde_json::from_str::<Document>(&t).map_err(|e| e.to_string()))
        {
            Ok(doc) => {
                self.new_document();
                let max_id = doc.shapes.iter().map(|s| s.id).max().unwrap_or(0);
                self.next_id = doc.next_id.max(max_id + 1);
                self.shapes = doc.shapes;
                self.doc_path = Some(path);
                self.zoom_to_fit();
                self.set_status(format!("Opened {}", self.doc_name()), false);
            }
            Err(e) => self.set_status(format!("Could not open file: {e}"), true),
        }
    }

    fn save_document(&mut self, save_as: bool) {
        let path = match (&self.doc_path, save_as) {
            (Some(p), false) => p.clone(),
            _ => {
                let Some(p) = rfd::FileDialog::new()
                    .add_filter("Visual Thinking canvas", &[DOC_EXT])
                    .set_file_name(format!("{}.{}", self.doc_name(), DOC_EXT))
                    .save_file()
                else {
                    return;
                };
                p
            }
        };
        let doc = Document {
            shapes: self.shapes.clone(),
            next_id: self.next_id,
        };
        match serde_json::to_string_pretty(&doc)
            .map_err(|e| e.to_string())
            .and_then(|t| std::fs::write(&path, t).map_err(|e| e.to_string()))
        {
            Ok(()) => {
                self.doc_path = Some(path);
                self.dirty = false;
                self.set_status(format!("Saved {}", self.doc_name()), false);
            }
            Err(e) => self.set_status(format!("Could not save: {e}"), true),
        }
    }

    fn export_png(&mut self) {
        if self.shapes.is_empty() {
            self.set_status("Nothing to export: the canvas is empty", true);
            return;
        }
        let Some(path) = rfd::FileDialog::new()
            .add_filter("PNG image", &["png"])
            .set_file_name(format!("{}.png", self.doc_name()))
            .save_file()
        else {
            return;
        };
        match export::render_png(&self.shapes, self.settings.png_scale, Some(Color::WHITE))
            .and_then(|b| std::fs::write(&path, b).map_err(|e| e.to_string()))
        {
            Ok(()) => self.set_status(format!("Exported PNG to {}", path.display()), false),
            Err(e) => self.set_status(format!("PNG export failed: {e}"), true),
        }
    }

    fn export_pdf(&mut self) {
        if self.shapes.is_empty() {
            self.set_status("Nothing to export: the canvas is empty", true);
            return;
        }
        let Some(path) = rfd::FileDialog::new()
            .add_filter("PDF document", &["pdf"])
            .set_file_name(format!("{}.pdf", self.doc_name()))
            .save_file()
        else {
            return;
        };
        match export::render_pdf(&self.shapes)
            .and_then(|b| std::fs::write(&path, b).map_err(|e| e.to_string()))
        {
            Ok(()) => self.set_status(format!("Exported PDF to {}", path.display()), false),
            Err(e) => self.set_status(format!("PDF export failed: {e}"), true),
        }
    }

    // ------------------------------------------------ library files --

    /// Export the current library to a `.vtlib` file.
    fn export_library(&mut self) {
        let Some(lib) = self.libs.libraries.get(self.current_lib).cloned() else {
            return;
        };
        let Some(path) = rfd::FileDialog::new()
            .add_filter("Visual Thinking library", &[LIBRARY_EXT])
            .set_file_name(format!("{}.{}", lib.name, LIBRARY_EXT))
            .save_file()
        else {
            return;
        };
        match lib
            .to_json()
            .and_then(|t| std::fs::write(&path, t).map_err(|e| e.to_string()))
        {
            Ok(()) => self.set_status(
                format!(
                    "Exported library \"{}\" ({} images) to {}",
                    lib.name,
                    lib.items.len(),
                    path.display()
                ),
                false,
            ),
            Err(e) => self.set_status(format!("Library export failed: {e}"), true),
        }
    }

    /// Import a `.vtlib` file as a new library and switch to it.
    fn import_library(&mut self) {
        let Some(path) = rfd::FileDialog::new()
            .add_filter("Visual Thinking library", &[LIBRARY_EXT, "json"])
            .pick_file()
        else {
            return;
        };
        match std::fs::read_to_string(&path)
            .map_err(|e| e.to_string())
            .and_then(|t| Library::from_json(&t))
        {
            Ok(lib) => {
                let idx = self.libs.import(lib);
                self.current_lib = idx;
                self.save_libs();
                let l = &self.libs.libraries[idx];
                self.set_status(
                    format!(
                        "Imported library \"{}\" with {} images",
                        l.name,
                        l.items.len()
                    ),
                    false,
                );
            }
            Err(e) => self.set_status(format!("Could not import library: {e}"), true),
        }
    }

    // ---------------------------------------------------------- shortcuts --

    fn handle_shortcuts(&mut self, ctx: &egui::Context) {
        if self.dialog.is_some() {
            if ctx.input(|i| i.key_pressed(Key::Escape)) {
                self.dialog = None;
            }
            return;
        }
        if ctx.wants_keyboard_input() {
            return;
        }
        let sc = |m: Modifiers, k: Key| KeyboardShortcut::new(m, k);
        let cmd = Modifiers::COMMAND;
        let cmd_shift = Modifiers::COMMAND | Modifiers::SHIFT;

        let consumed = |s: KeyboardShortcut| ctx.input_mut(|i| i.consume_shortcut(&s));

        if consumed(sc(cmd_shift, Key::Z)) || consumed(sc(cmd, Key::Y)) {
            self.redo();
        }
        if consumed(sc(cmd, Key::Z)) {
            self.undo();
        }
        if consumed(sc(cmd, Key::A)) {
            self.select_all();
        }
        if consumed(sc(cmd, Key::D)) {
            self.duplicate_selection();
        }
        if consumed(sc(cmd_shift, Key::G)) {
            self.ungroup_selection();
        }
        if consumed(sc(cmd, Key::G)) {
            self.group_selection();
        }
        if consumed(sc(cmd, Key::L)) && !self.selection.is_empty() {
            self.open_add_to_library();
        }
        if consumed(sc(cmd_shift, Key::S)) {
            self.save_document(true);
        }
        if consumed(sc(cmd, Key::S)) {
            self.save_document(false);
        }
        if consumed(sc(cmd, Key::O)) {
            self.request(Pending::Open);
        }
        if consumed(sc(cmd, Key::N)) {
            self.request(Pending::New);
        }
        if consumed(sc(cmd_shift, Key::E)) {
            self.export_pdf();
        }
        if consumed(sc(cmd, Key::E)) {
            self.export_png();
        }
        if consumed(sc(cmd, Key::Comma)) {
            self.settings_open = !self.settings_open;
        }
        if consumed(sc(cmd, Key::Num0)) {
            self.reset_view();
        }
        if consumed(sc(cmd, Key::Num1)) {
            self.zoom_to_fit();
        }
        if consumed(sc(cmd, Key::Plus)) || consumed(sc(cmd, Key::Equals)) {
            self.zoom_by(1.25, self.canvas_rect.center());
        }
        if consumed(sc(cmd, Key::Minus)) {
            self.zoom_by(0.8, self.canvas_rect.center());
        }

        let (del, esc, plain) = ctx.input(|i| {
            (
                i.key_pressed(Key::Delete) || i.key_pressed(Key::Backspace),
                i.key_pressed(Key::Escape),
                i.modifiers.is_none(),
            )
        });
        if del {
            self.delete_selection();
        }
        if esc {
            if self.drag.is_some() {
                self.drag = None;
            } else {
                self.selection.clear();
            }
        }
        if plain {
            for tool in Tool::ALL {
                if ctx.input(|i| i.key_pressed(tool.hotkey())) {
                    self.tool = tool;
                }
            }
        }
    }

    // ----------------------------------------------------------- dialogs --

    fn open_dialog(&mut self, d: Dialog) {
        self.dialog = Some(d);
        self.dialog_fresh = true;
    }

    fn open_add_to_library(&mut self) {
        let lib = self
            .current_lib
            .min(self.libs.libraries.len().saturating_sub(1));
        let name = format!(
            "Image {}",
            self.libs
                .libraries
                .get(lib)
                .map(|l| l.items.len() + 1)
                .unwrap_or(1)
        );
        self.open_dialog(Dialog::AddToLibrary { name, lib });
    }

    /// Text field that grabs focus when the dialog opens and reports Enter.
    fn dialog_text_field(&mut self, ui: &mut Ui, text: &mut String) -> bool {
        let resp = ui.add(egui::TextEdit::singleline(text).desired_width(260.0));
        if self.dialog_fresh {
            resp.request_focus();
            self.dialog_fresh = false;
        }
        resp.lost_focus() && ui.input(|i| i.key_pressed(Key::Enter))
    }

    fn show_dialogs(&mut self, ctx: &egui::Context) {
        let Some(mut dialog) = self.dialog.take() else {
            return;
        };
        let mut keep = true;
        let title = match &dialog {
            Dialog::AddToLibrary { .. } => "Add selection to library",
            Dialog::NewLibrary { .. } => "New library",
            Dialog::RenameLibrary { .. } => "Rename library",
            Dialog::RenameItem { .. } => "Rename image",
            Dialog::DeleteLibrary { .. } => "Delete library",
            Dialog::Confirm { .. } => "Unsaved changes",
            Dialog::About => "About Visual Thinking",
        };
        egui::Window::new(title)
            .anchor(Align2::CENTER_CENTER, Vec2::ZERO)
            .collapsible(false)
            .resizable(false)
            .show(ctx, |ui| {
                ui.set_min_width(300.0);
                match &mut dialog {
                    Dialog::AddToLibrary { name, lib } => {
                        let n = self.selection.len();
                        ui.label(format!("Turn the {} selected shape{} into a reusable image.", n, if n == 1 { "" } else { "s" }));
                        ui.add_space(6.0);
                        ui.label("Name");
                        let mut name_tmp = std::mem::take(name);
                        let enter = self.dialog_text_field(ui, &mut name_tmp);
                        *name = name_tmp;
                        ui.add_space(6.0);
                        ui.label("Library");
                        egui::ComboBox::from_id_salt("add_lib").width(260.0).selected_text(self.libs.libraries.get(*lib).map(|l| l.name.as_str()).unwrap_or("")).show_ui(ui, |ui| {
                            for (i, l) in self.libs.libraries.iter().enumerate() {
                                ui.selectable_value(lib, i, &l.name);
                            }
                        });
                        ui.add_space(10.0);
                        ui.horizontal(|ui| {
                            if ui.button("Add").clicked() || enter {
                                self.add_selection_to_library(name.clone(), *lib);
                                keep = false;
                            }
                            if ui.button("Cancel").clicked() {
                                keep = false;
                            }
                        });
                    }
                    Dialog::NewLibrary { name } => {
                        ui.label("Library name");
                        let mut tmp = std::mem::take(name);
                        let enter = self.dialog_text_field(ui, &mut tmp);
                        *name = tmp;
                        ui.add_space(10.0);
                        ui.horizontal(|ui| {
                            let ok = !name.trim().is_empty();
                            if ui.add_enabled(ok, egui::Button::new("Create")).clicked() || (enter && ok) {
                                self.current_lib = self.libs.add_library(name.trim());
                                self.save_libs();
                                keep = false;
                            }
                            if ui.button("Cancel").clicked() {
                                keep = false;
                            }
                        });
                    }
                    Dialog::RenameLibrary { lib, name } => {
                        ui.label("New name");
                        let mut tmp = std::mem::take(name);
                        let enter = self.dialog_text_field(ui, &mut tmp);
                        *name = tmp;
                        ui.add_space(10.0);
                        ui.horizontal(|ui| {
                            let ok = !name.trim().is_empty();
                            if ui.add_enabled(ok, egui::Button::new("Rename")).clicked() || (enter && ok) {
                                if let Some(l) = self.libs.libraries.get_mut(*lib) {
                                    l.name = name.trim().to_string();
                                }
                                self.save_libs();
                                keep = false;
                            }
                            if ui.button("Cancel").clicked() {
                                keep = false;
                            }
                        });
                    }
                    Dialog::RenameItem { lib, id, name } => {
                        ui.label("New name");
                        let mut tmp = std::mem::take(name);
                        let enter = self.dialog_text_field(ui, &mut tmp);
                        *name = tmp;
                        ui.add_space(10.0);
                        ui.horizontal(|ui| {
                            let ok = !name.trim().is_empty();
                            if ui.add_enabled(ok, egui::Button::new("Rename")).clicked() || (enter && ok) {
                                if let Some(item) = self.libs.libraries.get_mut(*lib).and_then(|l| l.items.iter_mut().find(|i| i.id == *id)) {
                                    item.name = name.trim().to_string();
                                }
                                self.save_libs();
                                keep = false;
                            }
                            if ui.button("Cancel").clicked() {
                                keep = false;
                            }
                        });
                    }
                    Dialog::DeleteLibrary { lib } => {
                        let (name, count) = self.libs.libraries.get(*lib).map(|l| (l.name.clone(), l.items.len())).unwrap_or_default();
                        ui.label(format!("Delete library \"{name}\" and its {count} image{}? This cannot be undone.", if count == 1 { "" } else { "s" }));
                        ui.add_space(10.0);
                        ui.horizontal(|ui| {
                            if ui.button("Delete").clicked() {
                                if self.libs.libraries.len() > 1 && *lib < self.libs.libraries.len() {
                                    self.libs.libraries.remove(*lib);
                                    self.current_lib = self.current_lib.min(self.libs.libraries.len() - 1);
                                    self.save_libs();
                                }
                                keep = false;
                            }
                            if ui.button("Cancel").clicked() {
                                keep = false;
                            }
                        });
                    }
                    Dialog::About => {
                        ui.vertical_centered(|ui| {
                            ui.add_space(4.0);
                            ui.heading("Visual Thinking");
                            ui.label(egui::RichText::new(format!("Version {}", env!("CARGO_PKG_VERSION"))).weak());
                        });
                        ui.add_space(10.0);
                        egui::Grid::new("about_grid").num_columns(2).spacing([12.0, 6.0]).show(ui, |ui| {
                            ui.label(egui::RichText::new("Author").strong());
                            ui.label("David Valin Cabrera");
                            ui.end_row();
                            ui.label(egui::RichText::new("Email").strong());
                            ui.hyperlink_to("hola@davidvalin.com", "mailto:hola@davidvalin.com");
                            ui.end_row();
                            ui.label(egui::RichText::new("Website").strong());
                            ui.hyperlink_to("www.davidvalin.com", "https://www.davidvalin.com");
                            ui.end_row();
                        });
                        ui.add_space(12.0);
                        ui.vertical_centered(|ui| {
                            if ui.button("Close").clicked() {
                                keep = false;
                            }
                        });
                    }
                    Dialog::Confirm { message, pending } => {
                        ui.label(message.as_str());
                        ui.add_space(10.0);
                        ui.horizontal(|ui| {
                            if ui.button("Discard changes").clicked() {
                                let p = *pending;
                                keep = false;
                                self.dirty = false;
                                self.run_pending(p);
                            }
                            if ui.button("Cancel").clicked() {
                                keep = false;
                            }
                        });
                    }
                }
            });
        if keep && self.dialog.is_none() {
            self.dialog = Some(dialog);
        }
    }

    // ------------------------------------------------------------- menus --

    fn menu_bar(&mut self, ctx: &egui::Context) {
        egui::TopBottomPanel::top("menu_bar").show(ctx, |ui| {
            egui::menu::bar(ui, |ui| {
                ui.menu_button("File", |ui| {
                    if ui
                        .add(egui::Button::new("New canvas").shortcut_text("Ctrl+N"))
                        .clicked()
                    {
                        self.request(Pending::New);
                        ui.close_menu();
                    }
                    if ui
                        .add(egui::Button::new("Open…").shortcut_text("Ctrl+O"))
                        .clicked()
                    {
                        self.request(Pending::Open);
                        ui.close_menu();
                    }
                    if ui
                        .add(egui::Button::new("Save").shortcut_text("Ctrl+S"))
                        .clicked()
                    {
                        self.save_document(false);
                        ui.close_menu();
                    }
                    if ui
                        .add(egui::Button::new("Save as…").shortcut_text("Ctrl+Shift+S"))
                        .clicked()
                    {
                        self.save_document(true);
                        ui.close_menu();
                    }
                    ui.separator();
                    if ui
                        .add(egui::Button::new("Export PNG…").shortcut_text("Ctrl+E"))
                        .clicked()
                    {
                        self.export_png();
                        ui.close_menu();
                    }
                    if ui
                        .add(egui::Button::new("Export PDF…").shortcut_text("Ctrl+Shift+E"))
                        .clicked()
                    {
                        self.export_pdf();
                        ui.close_menu();
                    }
                    ui.separator();
                    if ui.button("Import library…").clicked() {
                        self.import_library();
                        ui.close_menu();
                    }
                    if ui.button("Export current library…").clicked() {
                        self.export_library();
                        ui.close_menu();
                    }
                    ui.horizontal(|ui| {
                        ui.label("PNG scale");
                        ui.add(
                            egui::DragValue::new(&mut self.settings.png_scale)
                                .range(0.5..=8.0)
                                .speed(0.1)
                                .suffix("×"),
                        );
                    });
                    ui.separator();
                    if ui.button("Quit").clicked() {
                        ctx.send_viewport_cmd(egui::ViewportCommand::Close);
                    }
                });
                ui.menu_button("Edit", |ui| {
                    if ui
                        .add_enabled(
                            !self.undo.is_empty(),
                            egui::Button::new("Undo").shortcut_text("Ctrl+Z"),
                        )
                        .clicked()
                    {
                        self.undo();
                        ui.close_menu();
                    }
                    if ui
                        .add_enabled(
                            !self.redo.is_empty(),
                            egui::Button::new("Redo").shortcut_text("Ctrl+Shift+Z"),
                        )
                        .clicked()
                    {
                        self.redo();
                        ui.close_menu();
                    }
                    ui.separator();
                    if ui
                        .add(egui::Button::new("Select all").shortcut_text("Ctrl+A"))
                        .clicked()
                    {
                        self.select_all();
                        ui.close_menu();
                    }
                    let has_sel = !self.selection.is_empty();
                    if ui
                        .add_enabled(
                            has_sel,
                            egui::Button::new("Duplicate").shortcut_text("Ctrl+D"),
                        )
                        .clicked()
                    {
                        self.duplicate_selection();
                        ui.close_menu();
                    }
                    if ui
                        .add_enabled(has_sel, egui::Button::new("Delete").shortcut_text("Del"))
                        .clicked()
                    {
                        self.delete_selection();
                        ui.close_menu();
                    }
                    ui.separator();
                    if ui
                        .add_enabled(
                            self.selection.len() >= 2,
                            egui::Button::new("Group").shortcut_text("Ctrl+G"),
                        )
                        .clicked()
                    {
                        self.group_selection();
                        ui.close_menu();
                    }
                    if ui
                        .add_enabled(
                            has_sel,
                            egui::Button::new("Detach shapes").shortcut_text("Ctrl+Shift+G"),
                        )
                        .clicked()
                    {
                        self.ungroup_selection();
                        ui.close_menu();
                    }
                    ui.separator();
                    if ui
                        .add_enabled(
                            has_sel,
                            egui::Button::new("Add selection to library…").shortcut_text("Ctrl+L"),
                        )
                        .clicked()
                    {
                        self.open_add_to_library();
                        ui.close_menu();
                    }
                    ui.separator();
                    if ui
                        .add(egui::Button::new("Settings…").shortcut_text("Ctrl+,"))
                        .clicked()
                    {
                        self.settings_open = true;
                        ui.close_menu();
                    }
                });
                ui.menu_button("View", |ui| {
                    if ui
                        .add(egui::Button::new("Zoom to fit").shortcut_text("Ctrl+1"))
                        .clicked()
                    {
                        self.zoom_to_fit();
                        ui.close_menu();
                    }
                    if ui
                        .add(egui::Button::new("Reset zoom").shortcut_text("Ctrl+0"))
                        .clicked()
                    {
                        self.reset_view();
                        ui.close_menu();
                    }
                    if ui
                        .add(egui::Button::new("Zoom in").shortcut_text("Ctrl++"))
                        .clicked()
                    {
                        self.zoom_by(1.25, self.canvas_rect.center());
                    }
                    if ui
                        .add(egui::Button::new("Zoom out").shortcut_text("Ctrl+-"))
                        .clicked()
                    {
                        self.zoom_by(0.8, self.canvas_rect.center());
                    }
                    ui.separator();
                    ui.checkbox(&mut self.settings.show_grid, "Show grid");
                });
                ui.menu_button("Help", |ui| {
                    if ui.button("About Visual Thinking…").clicked() {
                        self.open_dialog(Dialog::About);
                        ui.close_menu();
                    }
                });
            });
        });
    }

    fn status_bar(&mut self, ctx: &egui::Context) {
        egui::TopBottomPanel::bottom("status_bar").show(ctx, |ui| {
            ui.horizontal(|ui| {
                let status = match &self.status {
                    Some((msg, at, is_err)) if at.elapsed().as_secs_f32() < 6.0 => Some((msg.clone(), *is_err)),
                    _ => None,
                };
                match status {
                    Some((msg, true)) => {
                        ui.colored_label(Color32::from_rgb(190, 40, 40), msg);
                    }
                    Some((msg, false)) => {
                        ui.label(msg);
                    }
                    None => {
                        let hint = match self.tool {
                            Tool::Eraser => format!(
                                "{}: {}. Hover the eraser button to change type.",
                                self.settings.eraser_mode.label(),
                                self.settings.eraser_mode.description()
                            ),
                            Tool::Highlighter => {
                                format!("Highlighter \"{}\": drag to highlight. Hover the button for other pens; edit them in Settings.", self.settings.active_pen().name)
                            }
                            t => t.hint().to_string(),
                        };
                        ui.label(egui::RichText::new(hint).weak());
                    }
                }
                ui.with_layout(egui::Layout::right_to_left(Align::Center), |ui| {
                    ui.label(egui::RichText::new(format!("{:.0}%", self.zoom * 100.0)).weak()).on_hover_text("Zoom. Ctrl+scroll to zoom, scroll or middle-drag to pan, Space+drag to pan.");
                    ui.separator();
                    let n = self.shapes.len();
                    let sel = self.selection.len();
                    let txt = if sel > 0 { format!("{sel} of {n} selected") } else { format!("{n} shape{}", if n == 1 { "" } else { "s" }) };
                    ui.label(egui::RichText::new(txt).weak());
                });
            });
        });
    }

    // -------------------------------------------------------- tool strip --

    fn tool_strip(&mut self, ui: &mut Ui) {
        egui::Frame::none()
            .fill(ui.visuals().panel_fill)
            .inner_margin(egui::Margin::symmetric(8.0, 6.0))
            .show(ui, |ui| {
                ui.horizontal(|ui| {
                    ui.spacing_mut().item_spacing.x = 4.0;
                    for tool in Tool::ALL {
                        if tool.has_dropdown() {
                            self.tool_dropdown_button(ui, tool);
                        } else if tool_button(ui, tool, self.tool == tool, Color32::TRANSPARENT)
                            .clicked()
                        {
                            self.tool = tool;
                        }
                        if tool == Tool::Select {
                            ui.add_space(6.0);
                            ui.separator();
                            ui.add_space(6.0);
                        }
                    }
                    ui.add_space(6.0);
                    ui.separator();
                    ui.add_space(6.0);

                    let mut c = self.stroke_color.to_egui();
                    if ui
                        .color_edit_button_srgba(&mut c)
                        .on_hover_text("Stroke colour")
                        .changed()
                    {
                        self.stroke_color = Color::from_egui(c);
                        self.apply_style_to_selection();
                    }
                    if ui
                        .add(
                            egui::DragValue::new(&mut self.stroke_width)
                                .range(0.5..=30.0)
                                .speed(0.1)
                                .suffix(" px"),
                        )
                        .on_hover_text("Stroke width")
                        .changed()
                    {
                        self.apply_style_to_selection();
                    }
                    ui.add_space(6.0);
                    if ui
                        .checkbox(&mut self.fill_enabled, "Fill")
                        .on_hover_text("Fill rectangles and ellipses")
                        .changed()
                    {
                        self.apply_style_to_selection();
                    }
                    if self.fill_enabled {
                        let mut f = self.fill_color.to_egui();
                        if ui
                            .color_edit_button_srgba(&mut f)
                            .on_hover_text("Fill colour")
                            .changed()
                        {
                            self.fill_color = Color::from_egui(f);
                            self.apply_style_to_selection();
                        }
                    }

                    ui.add_space(6.0);
                    ui.separator();
                    ui.add_space(6.0);
                    let has_sel = !self.selection.is_empty();
                    if ui
                        .add_enabled(has_sel, egui::Button::new("Add to library"))
                        .on_hover_text("Store the selected shapes as a reusable image (Ctrl+L)")
                        .clicked()
                    {
                        self.open_add_to_library();
                    }
                    if ui
                        .add_enabled(has_sel, egui::Button::new("Delete"))
                        .clicked()
                    {
                        self.delete_selection();
                    }
                    let settings_btn = ui
                        .selectable_label(self.settings_open, "Settings")
                        .on_hover_text(
                            "Highlighter pens, eraser, cursor and export settings (Ctrl+,)",
                        );
                    if settings_btn.clicked() {
                        self.settings_open = !self.settings_open;
                    }
                    if self.settings_anchor.is_none() {
                        self.settings_anchor =
                            Some(settings_btn.rect.left_bottom() + Vec2::new(0.0, 8.0));
                    }

                    ui.with_layout(egui::Layout::right_to_left(Align::Center), |ui| {
                        if ui.button("Export PDF").clicked() {
                            self.export_pdf();
                        }
                        if ui.button("Export PNG").clicked() {
                            self.export_png();
                        }
                    });
                });
            });
    }

    /// Load the style of shape `id` into the toolbar so edits apply to it.
    fn adopt_style(&mut self, id: u64) {
        let Some(s) = self.shapes.iter().find(|s| s.id == id) else {
            return;
        };
        if matches!(s.kind, Kind::Group { .. } | Kind::Highlight { .. }) {
            return;
        }
        self.stroke_color = s.style.color;
        self.stroke_width = s.style.width;
        if matches!(s.kind, Kind::Rect { .. } | Kind::Ellipse { .. }) {
            self.fill_enabled = s.style.fill.is_some();
            if let Some(f) = s.style.fill {
                self.fill_color = f;
            }
        }
    }

    /// Restyle the selected shapes when the user changes colour/width/fill
    /// while something is selected.
    fn apply_style_to_selection(&mut self) {
        if self.selection.is_empty() {
            return;
        }
        let new_style = |s: &Shape, app: &App| -> Style {
            let fill = match s.kind {
                Kind::Rect { .. } | Kind::Ellipse { .. } if app.fill_enabled => {
                    Some(app.fill_color)
                }
                _ => None,
            };
            Style {
                color: app.stroke_color,
                width: app.stroke_width,
                fill,
                ..s.style
            }
        };
        let changed = self.shapes.iter().any(|s| {
            self.selection.contains(&s.id)
                && !matches!(s.kind, Kind::Group { .. } | Kind::Highlight { .. })
                && s.style != new_style(s, self)
        });
        if !changed {
            return;
        }
        if !self.style_undo_pushed {
            self.push_undo();
            self.style_undo_pushed = true;
        }
        let (color, width, fill_enabled, fill_color) = (
            self.stroke_color,
            self.stroke_width,
            self.fill_enabled,
            self.fill_color,
        );
        for s in self
            .shapes
            .iter_mut()
            .filter(|s| self.selection.contains(&s.id))
        {
            if matches!(s.kind, Kind::Group { .. } | Kind::Highlight { .. }) {
                continue;
            }
            let fill = match s.kind {
                Kind::Rect { .. } | Kind::Ellipse { .. } if fill_enabled => Some(fill_color),
                _ => None,
            };
            s.style = Style {
                color,
                width,
                fill,
                ..s.style
            };
        }
    }

    // -------------------------------------------- dropdown tool buttons --

    /// A tool button that opens a dropdown of variants (highlighter pens or
    /// eraser types) when clicked or hovered.
    fn tool_dropdown_button(&mut self, ui: &mut Ui, tool: Tool) {
        let accent = if tool == Tool::Highlighter {
            self.settings.active_pen().color.to_egui()
        } else {
            Color32::TRANSPARENT
        };
        let resp = tool_button(ui, tool, self.tool == tool, accent);
        let popup_id = ui.make_persistent_id(("tool_dropdown", tool.name()));
        if resp.clicked() {
            self.tool = tool;
        }
        if resp.hovered() {
            ui.memory_mut(|m| m.open_popup(popup_id));
        }
        let popup_rect = egui::popup_below_widget(
            ui,
            popup_id,
            &resp,
            egui::PopupCloseBehavior::CloseOnClick,
            |ui| {
                ui.set_min_width(220.0);
                match tool {
                    Tool::Highlighter => {
                        ui.label(egui::RichText::new("Highlighter pens").small().weak());
                        let pens = self.settings.highlighters.clone();
                        for (i, pen) in pens.iter().enumerate() {
                            let active = i == self.settings.active_highlighter;
                            let row = ui.horizontal(|ui| {
                                let (swatch, _) =
                                    ui.allocate_exact_size(Vec2::new(44.0, 18.0), Sense::hover());
                                let style = pen.style();
                                let w = (pen.width * 0.5).clamp(4.0, 16.0);
                                ui.painter().add(egui::Shape::line(
                                    vec![
                                        Pos2::new(swatch.min.x + 2.0, swatch.center().y),
                                        Pos2::new(swatch.max.x - 2.0, swatch.center().y),
                                    ],
                                    Stroke::new(w, style.color.to_egui()),
                                ));
                                ui.selectable_label(active, &pen.name)
                            });
                            if row.inner.clicked() || row.response.clicked() {
                                self.settings.active_highlighter = i;
                                self.tool = Tool::Highlighter;
                            }
                        }
                    }
                    Tool::Eraser => {
                        ui.label(egui::RichText::new("Eraser types").small().weak());
                        for mode in EraserMode::ALL {
                            let active = mode == self.settings.eraser_mode;
                            let r = ui
                                .selectable_label(active, mode.label())
                                .on_hover_text(mode.description());
                            if r.clicked() {
                                self.settings.eraser_mode = mode;
                                self.tool = Tool::Eraser;
                            }
                        }
                    }
                    _ => {}
                }
                ui.separator();
                if ui.small_button("Settings…").clicked() {
                    self.settings_open = true;
                }
                ui.min_rect()
            },
        );
        if let Some(pr) = popup_rect {
            let pointer = ui.input(|i| i.pointer.latest_pos());
            let near = pointer
                .is_some_and(|p| resp.rect.expand(6.0).contains(p) || pr.expand(12.0).contains(p));
            if !near {
                ui.memory_mut(|m| {
                    if m.is_popup_open(popup_id) {
                        m.close_popup();
                    }
                });
            }
        }
    }

    // ---------------------------------------------------- settings window --

    fn settings_window(&mut self, ctx: &egui::Context) {
        if !self.settings_open {
            return;
        }
        let mut open = true;
        let mut window = egui::Window::new("Settings")
            .open(&mut open)
            .resizable(false)
            .collapsible(false)
            .default_width(380.0);
        if let Some(anchor) = self.settings_anchor {
            window = window.default_pos(anchor);
        }
        window.show(ctx, |ui| {
            ui.heading("Highlighter pens");
            ui.label(
                egui::RichText::new(
                    "Fat translucent markers. Pick one from the highlighter dropdown.",
                )
                .weak()
                .small(),
            );
            egui::Grid::new("pens_grid")
                .num_columns(5)
                .spacing([8.0, 6.0])
                .show(ui, |ui| {
                    ui.label(egui::RichText::new("Colour").small());
                    ui.label(egui::RichText::new("Name").small());
                    ui.label(egui::RichText::new("Opacity").small());
                    ui.label(egui::RichText::new("Width").small());
                    ui.label("");
                    ui.end_row();
                    let mut remove: Option<usize> = None;
                    let n = self.settings.highlighters.len();
                    for (i, pen) in self.settings.highlighters.iter_mut().enumerate() {
                        let mut rgb = [pen.color.r, pen.color.g, pen.color.b];
                        if ui.color_edit_button_srgb(&mut rgb).changed() {
                            pen.color = Color::rgb(rgb[0], rgb[1], rgb[2]);
                        }
                        ui.add(egui::TextEdit::singleline(&mut pen.name).desired_width(80.0));
                        let mut pct = pen.opacity * 100.0;
                        if ui
                            .add(
                                egui::Slider::new(&mut pct, 5.0..=100.0)
                                    .suffix("%")
                                    .show_value(true),
                            )
                            .changed()
                        {
                            pen.opacity = pct / 100.0;
                        }
                        ui.add(egui::Slider::new(&mut pen.width, 4.0..=60.0).suffix(" px"));
                        if ui
                            .add_enabled(n > 1, egui::Button::new("✕").small())
                            .on_hover_text("Remove this pen")
                            .clicked()
                        {
                            remove = Some(i);
                        }
                        ui.end_row();
                    }
                    if let Some(i) = remove {
                        self.settings.highlighters.remove(i);
                        self.settings.active_highlighter = self
                            .settings
                            .active_highlighter
                            .min(self.settings.highlighters.len() - 1);
                    }
                });
            ui.horizontal(|ui| {
                if ui.button("Add pen").clicked() {
                    let pen = self.settings.active_pen();
                    self.settings
                        .highlighters
                        .push(crate::settings::HighlighterPen {
                            name: format!("Pen {}", self.settings.highlighters.len() + 1),
                            ..pen
                        });
                }
                if ui.button("Restore default pens").clicked() {
                    self.settings.highlighters = default_highlighters();
                    self.settings.active_highlighter = 0;
                }
            });

            ui.add_space(10.0);
            ui.heading("Eraser");
            for mode in EraserMode::ALL {
                ui.radio_value(&mut self.settings.eraser_mode, mode, mode.label())
                    .on_hover_text(mode.description());
            }
            ui.horizontal(|ui| {
                ui.label("Eraser size");
                ui.add(
                    egui::Slider::new(&mut self.settings.eraser_radius, 2.0..=60.0).suffix(" px"),
                );
            });

            ui.add_space(10.0);
            ui.heading("Drawing cursor");
            ui.horizontal(|ui| {
                for mode in CursorMode::ALL {
                    ui.radio_value(&mut self.settings.cursor, mode, mode.label());
                }
            });
            ui.add_enabled_ui(self.settings.cursor == CursorMode::Dot, |ui| {
                ui.horizontal(|ui| {
                    ui.label("Dot size");
                    ui.add(
                        egui::Slider::new(&mut self.settings.cursor_dot_size, 1.0..=8.0)
                            .suffix(" px"),
                    );
                });
            });

            ui.add_space(10.0);
            ui.heading("Canvas & export");
            ui.checkbox(&mut self.settings.show_grid, "Show grid on the canvas");
            ui.horizontal(|ui| {
                ui.label("PNG export scale");
                ui.add(
                    egui::DragValue::new(&mut self.settings.png_scale)
                        .range(0.5..=8.0)
                        .speed(0.1)
                        .suffix("×"),
                );
            });
            ui.add_space(8.0);
            ui.label(
                egui::RichText::new(format!(
                    "Saved automatically to {}",
                    self.settings_path.display()
                ))
                .weak()
                .small(),
            );
        });
        self.settings_open = open;
    }

    // ------------------------------------------------------------ canvas --

    fn canvas(&mut self, ui: &mut Ui) {
        let rect = ui.available_rect_before_wrap();
        let resp = ui.allocate_rect(rect, Sense::click_and_drag());
        self.canvas_rect = rect;
        let painter = ui.painter_at(rect);
        painter.rect_filled(rect, 0.0, Color32::WHITE);

        self.canvas_input(ui, &resp);
        self.canvas_context_menu(&resp);

        let t = self.transform();
        if self.settings.show_grid {
            draw_grid(&painter, rect, t);
        }

        let mut r = EguiRenderer::new(&painter, t);
        render_shapes(&mut r, &self.shapes);
        if let Some(Drag::Drawing(s)) = &self.drag {
            render_shape(&mut r, s);
        }

        // Selection outlines.
        let accent = ui.visuals().selection.stroke.color;
        for s in self
            .shapes
            .iter()
            .filter(|s| self.selection.contains(&s.id))
        {
            let b = s.bbox();
            let sr = t.rect_to_screen(b.min, b.max).expand(4.0);
            dashed_rect(&painter, sr, Stroke::new(1.0_f32, accent));
        }
        if let Some(Drag::Rubber { start, current }) = &self.drag {
            let sr = t.rect_to_screen(*start, *current);
            painter.rect_filled(sr, 0.0, accent.linear_multiply(0.12));
            painter.rect_stroke(sr, 0.0, Stroke::new(1.0_f32, accent));
        }
        if let Some(Drag::EraseArea { start, current }) = &self.drag {
            let sr = t.rect_to_screen(*start, *current);
            let red = Color32::from_rgb(220, 60, 60);
            painter.rect_filled(sr, 0.0, red.linear_multiply(0.10));
            dashed_rect(&painter, sr, Stroke::new(1.0_f32, red));
        }

        // Cursor.
        if (resp.hovered() || resp.dragged()) && self.dialog.is_none() {
            let (space, pointer) = ui.input(|i| (i.key_down(Key::Space), i.pointer.latest_pos()));
            let icon = if space || resp.dragged_by(PointerButton::Middle) {
                CursorIcon::Grabbing
            } else {
                match (self.tool, &self.drag) {
                    (_, Some(Drag::Moving { .. })) => CursorIcon::Grabbing,
                    (_, Some(Drag::Scaling { .. })) => CursorIcon::ResizeNwSe,
                    (Tool::Select, _) => {
                        let hit = resp
                            .hover_pos()
                            .and_then(|p| self.hit_test(t.to_world(p), 6.0 / self.zoom));
                        match hit {
                            Some(id) if self.selection.contains(&id) => {
                                if ui.input(|i| i.modifiers.shift) {
                                    CursorIcon::ResizeNwSe
                                } else {
                                    CursorIcon::Move
                                }
                            }
                            Some(_) => CursorIcon::PointingHand,
                            None => CursorIcon::Default,
                        }
                    }
                    (Tool::Eraser, _) if self.settings.eraser_mode != EraserMode::Area => {
                        if let Some(p) = pointer.filter(|p| rect.contains(*p)) {
                            let fg = ui.ctx().layer_painter(egui::LayerId::new(
                                egui::Order::Foreground,
                                egui::Id::new("eraser_cursor"),
                            ));
                            let gray = Color32::from_gray(70);
                            fg.circle_stroke(
                                p,
                                self.settings.eraser_radius * self.zoom,
                                Stroke::new(1.0_f32, gray),
                            );
                            fg.circle_filled(p, 1.5, gray);
                        }
                        CursorIcon::None
                    }
                    _ => match self.settings.cursor {
                        CursorMode::Crosshair => CursorIcon::Crosshair,
                        CursorMode::Hidden => CursorIcon::None,
                        CursorMode::Dot => {
                            if let Some(p) = pointer.filter(|p| rect.contains(*p)) {
                                let fg = ui.ctx().layer_painter(egui::LayerId::new(
                                    egui::Order::Foreground,
                                    egui::Id::new("drawing_cursor"),
                                ));
                                fg.circle_filled(p, self.settings.cursor_dot_size, Color32::BLACK);
                            }
                            CursorIcon::None
                        }
                    },
                }
            };
            ui.ctx().set_cursor_icon(icon);
        }
    }

    /// Right-click menu on the canvas: acts on the shape under the pointer (or the
    /// current selection).
    fn canvas_context_menu(&mut self, resp: &egui::Response) {
        if self.dialog.is_some() {
            return;
        }
        if resp.secondary_clicked() {
            let t = self.transform();
            if let Some(p) = resp.interact_pointer_pos().map(|p| t.to_world(p)) {
                match self.hit_test(p, 6.0 / self.zoom) {
                    Some(id) if !self.selection.contains(&id) => {
                        self.selection.clear();
                        self.selection.insert(id);
                    }
                    Some(_) => {}
                    None => self.selection.clear(),
                }
            }
            if !self.selection.is_empty() {
                self.tool = Tool::Select;
            }
        }
        let has_sel = !self.selection.is_empty();
        let has_group = self
            .shapes
            .iter()
            .any(|s| self.selection.contains(&s.id) && matches!(s.kind, Kind::Group { .. }));
        resp.context_menu(|ui| {
            ui.set_min_width(200.0);
            if ui
                .add_enabled(
                    has_group,
                    egui::Button::new("Detach shapes").shortcut_text("Ctrl+Shift+G"),
                )
                .on_hover_text("Split the image into its original shapes so each can be edited")
                .clicked()
            {
                self.ungroup_selection();
                ui.close_menu();
            }
            if ui
                .add_enabled(
                    self.selection.len() >= 2,
                    egui::Button::new("Group").shortcut_text("Ctrl+G"),
                )
                .clicked()
            {
                self.group_selection();
                ui.close_menu();
            }
            ui.separator();
            if ui
                .add_enabled(
                    has_sel,
                    egui::Button::new("Add to library…").shortcut_text("Ctrl+L"),
                )
                .clicked()
            {
                self.open_add_to_library();
                ui.close_menu();
            }
            if ui
                .add_enabled(
                    has_sel,
                    egui::Button::new("Duplicate").shortcut_text("Ctrl+D"),
                )
                .clicked()
            {
                self.duplicate_selection();
                ui.close_menu();
            }
            if ui
                .add_enabled(has_sel, egui::Button::new("Bring to front"))
                .clicked()
            {
                self.reorder_selection(true);
                ui.close_menu();
            }
            if ui
                .add_enabled(has_sel, egui::Button::new("Send to back"))
                .clicked()
            {
                self.reorder_selection(false);
                ui.close_menu();
            }
            ui.separator();
            if ui
                .add_enabled(has_sel, egui::Button::new("Delete").shortcut_text("Del"))
                .clicked()
            {
                self.delete_selection();
                ui.close_menu();
            }
            if ui.button("Select all").clicked() {
                self.select_all();
                ui.close_menu();
            }
        });
    }

    /// Move the selected shapes to the top (`front`) or bottom of the draw order.
    fn reorder_selection(&mut self, front: bool) {
        if self.selection.is_empty() {
            return;
        }
        self.push_undo();
        let (sel, rest): (Vec<Shape>, Vec<Shape>) = std::mem::take(&mut self.shapes)
            .into_iter()
            .partition(|s| self.selection.contains(&s.id));
        self.shapes = if front {
            rest.into_iter().chain(sel).collect()
        } else {
            sel.into_iter().chain(rest).collect()
        };
    }

    fn canvas_input(&mut self, ui: &mut Ui, resp: &egui::Response) {
        if self.dialog.is_some() {
            return;
        }
        let t = self.transform();
        let (modifiers, press_origin, zoom_delta, scroll, space) = ui.input(|i| {
            (
                i.modifiers,
                i.pointer.press_origin(),
                i.zoom_delta(),
                i.smooth_scroll_delta,
                i.key_down(Key::Space),
            )
        });

        // Zoom & scroll-pan.
        if resp.hovered() {
            if zoom_delta != 1.0 {
                if let Some(hp) = resp.hover_pos() {
                    self.zoom_by(zoom_delta, hp);
                }
            } else if scroll != Vec2::ZERO && !modifiers.command && !modifiers.ctrl {
                self.pan += scroll;
            }
        }

        // Pan with middle / right button or Space + left drag.
        if resp.dragged_by(PointerButton::Middle)
            || resp.dragged_by(PointerButton::Secondary)
            || (space && resp.dragged_by(PointerButton::Primary))
        {
            self.pan += resp.drag_delta();
            return;
        }
        if space {
            return;
        }

        let pointer_world = resp.interact_pointer_pos().map(|p| t.to_world(p));
        let start_world = press_origin.map(|p| t.to_world(p)).or(pointer_world);
        let tol = 6.0 / self.zoom;
        let shift = modifiers.shift;

        if self.tool == Tool::Select {
            if resp.drag_started_by(PointerButton::Primary) {
                if let Some(start) = start_world {
                    match self.hit_test(start, tol) {
                        Some(id) if shift && self.selection.contains(&id) => {
                            // Shift+drag on the selection: resize it. The corner of the
                            // selection box opposite to the grab point stays fixed.
                            let original = self.selected_shapes();
                            if let Some(bb) = shapes_bbox(&original) {
                                let corners = [
                                    bb.min,
                                    P::new(bb.max.x, bb.min.y),
                                    bb.max,
                                    P::new(bb.min.x, bb.max.y),
                                ];
                                let nearest = (0..4)
                                    .min_by(|&i, &j| {
                                        start.dist(corners[i]).total_cmp(&start.dist(corners[j]))
                                    })
                                    .unwrap_or(0);
                                let anchor = corners[(nearest + 2) % 4];
                                let start_dist = start.dist(anchor).max(1.0);
                                self.push_undo();
                                self.drag = Some(Drag::Scaling {
                                    anchor,
                                    start_dist,
                                    original,
                                });
                            }
                        }
                        Some(id) => {
                            if !self.selection.contains(&id) {
                                if !shift {
                                    self.selection.clear();
                                    self.adopt_style(id);
                                }
                                self.selection.insert(id);
                            }
                            self.push_undo();
                            self.drag = Some(Drag::Moving { last: start });
                        }
                        None => {
                            if !shift {
                                self.selection.clear();
                            }
                            self.drag = Some(Drag::Rubber {
                                start,
                                current: start,
                            });
                        }
                    }
                }
            }
            if resp.dragged_by(PointerButton::Primary) {
                if let Some(cur) = pointer_world {
                    match &mut self.drag {
                        Some(Drag::Moving { last }) => {
                            let d = cur - *last;
                            *last = cur;
                            for s in self
                                .shapes
                                .iter_mut()
                                .filter(|s| self.selection.contains(&s.id))
                            {
                                s.translate(d);
                            }
                        }
                        Some(Drag::Rubber { current, .. }) => *current = cur,
                        Some(Drag::Scaling {
                            anchor,
                            start_dist,
                            original,
                        }) => {
                            let f = (cur.dist(*anchor) / *start_dist).clamp(0.05, 50.0);
                            for s in self
                                .shapes
                                .iter_mut()
                                .filter(|s| self.selection.contains(&s.id))
                            {
                                if let Some(o) = original.iter().find(|o| o.id == s.id) {
                                    let mut scaled = o.clone();
                                    scaled.scale_about(*anchor, f);
                                    *s = scaled;
                                }
                            }
                        }
                        _ => {}
                    }
                }
            }
            if resp.drag_stopped_by(PointerButton::Primary) {
                if let Some(Drag::Rubber { start, current }) = self.drag.take() {
                    let bb = BBox::from_corners(start, current);
                    for s in &self.shapes {
                        if s.bbox().intersects(&bb) {
                            self.selection.insert(s.id);
                        }
                    }
                }
                self.drag = None;
            }
            if resp.clicked_by(PointerButton::Primary) {
                if let Some(p) = pointer_world {
                    match self.hit_test(p, tol) {
                        Some(id) => {
                            if shift {
                                if !self.selection.remove(&id) {
                                    self.selection.insert(id);
                                }
                            } else {
                                self.selection.clear();
                                self.selection.insert(id);
                                self.adopt_style(id);
                            }
                        }
                        None => {
                            if !shift {
                                self.selection.clear();
                            }
                        }
                    }
                }
            }
            if resp.double_clicked_by(PointerButton::Primary) {
                // Double-click a group to ungroup it (quick way to edit an image).
                if let Some(id) = pointer_world.and_then(|p| self.hit_test(p, tol)) {
                    if self
                        .shapes
                        .iter()
                        .any(|s| s.id == id && matches!(s.kind, Kind::Group { .. }))
                    {
                        self.selection.clear();
                        self.selection.insert(id);
                        self.ungroup_selection();
                    }
                }
            }
            return;
        }

        if self.tool == Tool::Eraser {
            self.eraser_input(resp, pointer_world, start_world);
            return;
        }

        // Drawing tools.
        if resp.drag_started_by(PointerButton::Primary) {
            if let Some(start) = start_world {
                let id = self.alloc_id();
                let style = self.current_style(self.tool);
                let kind = match self.tool {
                    Tool::Pen => Kind::Freehand {
                        points: vec![start],
                    },
                    Tool::Highlighter => Kind::Highlight {
                        points: vec![start],
                    },
                    Tool::Line => Kind::Line { a: start, b: start },
                    Tool::Dotted => Kind::Dotted { a: start, b: start },
                    Tool::Arrow => Kind::Arrow { a: start, b: start },
                    Tool::Ellipse => Kind::Ellipse {
                        min: start,
                        max: start,
                    },
                    Tool::Rect => Kind::Rect {
                        min: start,
                        max: start,
                    },
                    Tool::Select | Tool::Eraser => unreachable!(),
                };
                self.selection.clear();
                self.drag = Some(Drag::Drawing(Shape { id, kind, style }));
            }
        }
        if resp.dragged_by(PointerButton::Primary) {
            if let (Some(Drag::Drawing(s)), Some(cur)) = (&mut self.drag, pointer_world) {
                update_shape_end(s, cur, shift);
            }
        }
        if resp.drag_stopped_by(PointerButton::Primary) {
            if let Some(Drag::Drawing(mut s)) = self.drag.take() {
                s.normalize();
                if !s.is_degenerate() {
                    self.push_undo();
                    self.shapes.push(s);
                }
            }
            self.drag = None;
        }
        if resp.clicked_by(PointerButton::Primary)
            && matches!(self.tool, Tool::Pen | Tool::Highlighter)
        {
            if let Some(p) = pointer_world {
                let id = self.alloc_id();
                let style = self.current_style(self.tool);
                let kind = if self.tool == Tool::Pen {
                    Kind::Freehand { points: vec![p] }
                } else {
                    Kind::Highlight { points: vec![p] }
                };
                self.push_undo();
                self.shapes.push(Shape { id, kind, style });
            }
        }
    }

    // ------------------------------------------------------------ eraser --

    fn eraser_input(
        &mut self,
        resp: &egui::Response,
        pointer_world: Option<P>,
        start_world: Option<P>,
    ) {
        let mode = self.settings.eraser_mode;
        let r = self.settings.eraser_radius.max(1.0);
        if mode == EraserMode::Area {
            if resp.drag_started_by(PointerButton::Primary) {
                if let Some(s) = start_world {
                    self.drag = Some(Drag::EraseArea {
                        start: s,
                        current: s,
                    });
                }
            }
            if resp.dragged_by(PointerButton::Primary) {
                if let (Some(Drag::EraseArea { current, .. }), Some(cur)) =
                    (&mut self.drag, pointer_world)
                {
                    *current = cur;
                }
            }
            if resp.drag_stopped_by(PointerButton::Primary) {
                if let Some(Drag::EraseArea { start, current }) = self.drag.take() {
                    let bb = BBox::from_corners(start, current);
                    let doomed: HashSet<u64> = self
                        .shapes
                        .iter()
                        .filter(|s| {
                            let b = s.bbox();
                            bb.contains(b.min) && bb.contains(b.max)
                        })
                        .map(|s| s.id)
                        .collect();
                    if !doomed.is_empty() {
                        self.push_undo();
                        self.shapes.retain(|s| !doomed.contains(&s.id));
                        self.prune_selection();
                    }
                }
                self.drag = None;
            }
            return;
        }

        if resp.drag_started_by(PointerButton::Primary) {
            if let Some(s) = start_world {
                self.erase_undo_pushed = false;
                self.drag = Some(Drag::Erasing { last: s });
                self.erase_along(s, s, r, mode);
            }
        }
        if resp.dragged_by(PointerButton::Primary) {
            let step = if let (Some(Drag::Erasing { last }), Some(cur)) =
                (&mut self.drag, pointer_world)
            {
                let l = *last;
                *last = cur;
                Some((l, cur))
            } else {
                None
            };
            if let Some((l, c)) = step {
                self.erase_along(l, c, r, mode);
            }
        }
        if resp.drag_stopped_by(PointerButton::Primary) {
            self.drag = None;
        }
        if resp.clicked_by(PointerButton::Primary) {
            if let Some(p) = pointer_world {
                self.erase_undo_pushed = false;
                self.erase_along(p, p, r, mode);
            }
        }
    }

    /// Apply the eraser along the capsule `a`-`b` with radius `r`.
    fn erase_along(&mut self, a: P, b: P, r: f32, mode: EraserMode) {
        let capsule = BBox::from_corners(a, b).expand(r);
        if !self.shapes.iter().any(|s| s.bbox().intersects(&capsule)) {
            return;
        }
        let snapshot = self.shapes.clone();
        let mut changed = false;
        let shapes = std::mem::take(&mut self.shapes);
        let mut next_id = self.next_id;
        let mut alloc = || {
            let id = next_id;
            next_id += 1;
            id
        };
        self.shapes = erase_in(shapes, a, b, r, mode, &mut alloc, &mut changed);
        self.next_id = next_id;
        if changed {
            if !self.erase_undo_pushed {
                self.undo.push(snapshot);
                if self.undo.len() > MAX_UNDO {
                    self.undo.remove(0);
                }
                self.redo.clear();
                self.erase_undo_pushed = true;
            }
            self.dirty = true;
            self.prune_selection();
        }
    }

    // ----------------------------------------------------- library panel --

    fn library_panel(&mut self, ctx: &egui::Context) {
        egui::SidePanel::left("library_panel").resizable(true).default_width(250.0).width_range(190.0..=520.0).show(ctx, |ui| {
            ui.add_space(6.0);
            ui.horizontal(|ui| {
                ui.heading("Library");
                ui.with_layout(egui::Layout::right_to_left(Align::Center), |ui| {
                    ui.menu_button("…", |ui| {
                        if ui.button("New library…").clicked() {
                            self.open_dialog(Dialog::NewLibrary { name: String::new() });
                            ui.close_menu();
                        }
                        if ui.button("Rename library…").clicked() {
                            let name = self.libs.libraries.get(self.current_lib).map(|l| l.name.clone()).unwrap_or_default();
                            self.open_dialog(Dialog::RenameLibrary { lib: self.current_lib, name });
                            ui.close_menu();
                        }
                        if ui.add_enabled(self.libs.libraries.len() > 1, egui::Button::new("Delete library…")).clicked() {
                            self.open_dialog(Dialog::DeleteLibrary { lib: self.current_lib });
                            ui.close_menu();
                        }
                        ui.separator();
                        if ui.button("Import library…").on_hover_text("Add a library from a .vtlib file").clicked() {
                            self.import_library();
                            ui.close_menu();
                        }
                        if ui.button("Export library…").on_hover_text("Save this library as a .vtlib file to share or back up").clicked() {
                            self.export_library();
                            ui.close_menu();
                        }
                        ui.separator();
                        ui.label(egui::RichText::new(format!("Stored in {}", self.libs_path.display())).weak().small());
                    })
                    .response
                    .on_hover_text("Library options");
                    if ui.button("+").on_hover_text("New library").clicked() {
                        self.open_dialog(Dialog::NewLibrary { name: String::new() });
                    }
                });
            });
            ui.add_space(4.0);

            self.current_lib = self.current_lib.min(self.libs.libraries.len().saturating_sub(1));
            let selected_name = self.libs.libraries.get(self.current_lib).map(|l| l.name.clone()).unwrap_or_default();
            egui::ComboBox::from_id_salt("library_select").width(ui.available_width()).selected_text(selected_name).show_ui(ui, |ui| {
                for (i, l) in self.libs.libraries.iter().enumerate() {
                    ui.selectable_value(&mut self.current_lib, i, format!("{} ({})", l.name, l.items.len()));
                }
            });
            ui.add_space(4.0);
            ui.add(egui::TextEdit::singleline(&mut self.search).hint_text("Search images…").desired_width(f32::INFINITY));
            ui.add_space(4.0);
            ui.separator();

            let lib_idx = self.current_lib;
            let mut actions: Vec<LibAction> = Vec::new();
            egui::ScrollArea::vertical().auto_shrink([false, false]).drag_to_scroll(false).show(ui, |ui| {
                let Some(lib) = self.libs.libraries.get(lib_idx) else { return };
                let matching: Vec<&LibraryItem> = lib.items.iter().filter(|i| i.matches(&self.search)).collect();
                if lib.items.is_empty() {
                    ui.add_space(12.0);
                    ui.label(egui::RichText::new("This library is empty.\n\nDraw something, select it and press \"Add to library\" (Ctrl+L) to store it here.").weak());
                    return;
                }
                if matching.is_empty() {
                    ui.add_space(12.0);
                    ui.label(egui::RichText::new("No images match your search.").weak());
                    return;
                }
                let cell = Vec2::new(104.0, 126.0);
                ui.spacing_mut().item_spacing = Vec2::new(6.0, 6.0);
                ui.horizontal_wrapped(|ui| {
                    for item in matching {
                        ui.allocate_ui_with_layout(cell, egui::Layout::top_down(Align::Center), |ui| {
                            let (rect, resp) = ui.allocate_exact_size(Vec2::splat(96.0), Sense::click_and_drag());
                            let hovered = resp.hovered() || self.lib_drag == Some((lib_idx, item.id));
                            let border = if hovered { ui.visuals().selection.stroke.color } else { ui.visuals().widgets.noninteractive.bg_stroke.color };
                            let p = ui.painter_at(rect);
                            p.rect_filled(rect, 6.0, Color32::WHITE);
                            p.rect_stroke(rect, 6.0, Stroke::new(1.0_f32, border));
                            let t = Transform::fit(P::new(0.0, 0.0), P::new(item.width, item.height), rect.shrink(10.0), 2.0);
                            render_shapes(&mut EguiRenderer::new(&p, t), &item.shapes);

                            let resp = resp.on_hover_text(format!("{}\nClick to insert, or drag onto the canvas.\nRight-click for options.", item.name));
                            if resp.clicked() {
                                actions.push(LibAction::Insert(lib_idx, item.id));
                            }
                            if resp.drag_started() {
                                actions.push(LibAction::StartDrag(lib_idx, item.id));
                            }
                            resp.context_menu(|ui| {
                                if ui.button("Insert into canvas").clicked() {
                                    actions.push(LibAction::Insert(lib_idx, item.id));
                                    ui.close_menu();
                                }
                                if ui.button("Rename…").clicked() {
                                    actions.push(LibAction::Rename(lib_idx, item.id));
                                    ui.close_menu();
                                }
                                if ui.button("Delete").clicked() {
                                    actions.push(LibAction::Delete(lib_idx, item.id));
                                    ui.close_menu();
                                }
                            });
                            ui.add(egui::Label::new(egui::RichText::new(&item.name).small()).truncate());
                        });
                    }
                });
            });

            for a in actions {
                match a {
                    LibAction::Insert(lib, id) => {
                        let c = self.visible_center_world();
                        self.insert_library_item(lib, id, c);
                    }
                    LibAction::StartDrag(lib, id) => self.lib_drag = Some((lib, id)),
                    LibAction::Rename(lib, id) => {
                        let name = self.libs.libraries.get(lib).and_then(|l| l.items.iter().find(|i| i.id == id)).map(|i| i.name.clone()).unwrap_or_default();
                        self.open_dialog(Dialog::RenameItem { lib, id, name });
                    }
                    LibAction::Delete(lib, id) => {
                        if let Some(l) = self.libs.libraries.get_mut(lib) {
                            l.items.retain(|i| i.id != id);
                        }
                        self.save_libs();
                    }
                }
            }
        });
    }

    /// Ghost preview while dragging a library image, and the drop itself.
    fn library_drag(&mut self, ctx: &egui::Context) {
        let Some((lib, id)) = self.lib_drag else {
            return;
        };
        let (down, pos) = ctx.input(|i| (i.pointer.any_down(), i.pointer.latest_pos()));
        let Some(item) = self
            .libs
            .libraries
            .get(lib)
            .and_then(|l| l.items.iter().find(|i| i.id == id))
        else {
            self.lib_drag = None;
            return;
        };
        if down {
            if let Some(pos) = pos {
                let painter = ctx.layer_painter(egui::LayerId::new(
                    egui::Order::Tooltip,
                    egui::Id::new("library_drag_ghost"),
                ));
                let over_canvas = self.canvas_rect.contains(pos);
                let zoom = if over_canvas { self.zoom } else { 0.5 };
                let origin = pos - Vec2::new(item.width, item.height) * zoom * 0.5;
                let mut r = EguiRenderer::new(&painter, Transform { origin, zoom });
                r.opacity = if over_canvas { 0.7 } else { 0.4 };
                render_shapes(&mut r, &item.shapes);
                ctx.set_cursor_icon(if over_canvas {
                    CursorIcon::Copy
                } else {
                    CursorIcon::NoDrop
                });
            }
            ctx.request_repaint();
        } else {
            if let Some(pos) = pos.filter(|p| self.canvas_rect.contains(*p)) {
                let center = self.transform().to_world(pos);
                self.insert_library_item(lib, id, center);
            }
            self.lib_drag = None;
        }
    }

    fn update_title(&mut self, ctx: &egui::Context) {
        let title = format!(
            "{}{} – Visual Thinking",
            self.doc_name(),
            if self.dirty { " •" } else { "" }
        );
        if title != self.last_title {
            ctx.send_viewport_cmd(egui::ViewportCommand::Title(title.clone()));
            self.last_title = title;
        }
    }
}

impl eframe::App for App {
    fn update(&mut self, ctx: &egui::Context, _frame: &mut eframe::Frame) {
        self.frame_ui(ctx);
    }
}

impl App {
    /// One frame of UI. Separate from `eframe::App::update` so it can run headless in tests.
    pub(crate) fn frame_ui(&mut self, ctx: &egui::Context) {
        if ctx.input(|i| i.pointer.any_released()) {
            self.style_undo_pushed = false;
        }
        self.handle_shortcuts(ctx);
        self.menu_bar(ctx);
        self.status_bar(ctx);
        self.library_panel(ctx);
        egui::CentralPanel::default()
            .frame(egui::Frame::none())
            .show(ctx, |ui| {
                ui.spacing_mut().item_spacing = Vec2::ZERO;
                self.tool_strip(ui);
                self.canvas(ui);
            });
        self.show_dialogs(ctx);
        self.settings_window(ctx);
        self.library_drag(ctx);
        self.update_title(ctx);
        if self.settings != self.saved_settings {
            if let Err(e) = self.settings.save(&self.settings_path) {
                self.set_status(format!("Could not save settings: {e}"), true);
            }
            self.saved_settings = self.settings.clone();
        }
        if self
            .status
            .as_ref()
            .is_some_and(|(_, at, _)| at.elapsed().as_secs_f32() < 6.5)
        {
            ctx.request_repaint_after(std::time::Duration::from_millis(500));
        }
    }
}

// ------------------------------------------------------------ free fns ----

/// Update the shape being drawn with the current pointer position.
fn update_shape_end(s: &mut Shape, cur: P, constrain: bool) {
    match &mut s.kind {
        Kind::Freehand { points } | Kind::Highlight { points } => {
            if points.last().is_none_or(|l| l.dist(cur) >= 0.75) {
                points.push(cur);
            }
        }
        Kind::Line { a, b } | Kind::Dotted { a, b } | Kind::Arrow { a, b } => {
            *b = if constrain { snap_angle(*a, cur) } else { cur };
        }
        Kind::Ellipse { min, max } | Kind::Rect { min, max } => {
            let mut end = cur;
            if constrain {
                let dx = cur.x - min.x;
                let dy = cur.y - min.y;
                let m = dx.abs().max(dy.abs());
                end = P::new(min.x + m * dx.signum(), min.y + m * dy.signum());
            }
            *max = end;
        }
        Kind::Group { .. } => {}
    }
}

/// Snap the vector `a -> p` to the nearest multiple of 45°.
fn snap_angle(a: P, p: P) -> P {
    let d = p - a;
    let len = d.len();
    if len < f32::EPSILON {
        return p;
    }
    let ang = d.y.atan2(d.x);
    let step = std::f32::consts::FRAC_PI_4;
    let snapped = (ang / step).round() * step;
    P::new(a.x + len * snapped.cos(), a.y + len * snapped.sin())
}

fn dashed_rect(painter: &egui::Painter, r: Rect, stroke: Stroke) {
    let pts = [
        r.left_top(),
        r.right_top(),
        r.right_bottom(),
        r.left_bottom(),
        r.left_top(),
    ];
    painter.extend(egui::Shape::dashed_line(&pts, stroke, 5.0, 4.0));
}

fn draw_grid(painter: &egui::Painter, rect: Rect, t: Transform) {
    let step = GRID_STEP * t.zoom;
    if step < 9.0 {
        return;
    }
    let color = Color32::from_gray(205);
    let min_w = t.to_world(rect.min);
    let max_w = t.to_world(rect.max);
    let x0 = (min_w.x / GRID_STEP).floor() * GRID_STEP;
    let y0 = (min_w.y / GRID_STEP).floor() * GRID_STEP;
    let mut y = y0;
    while y <= max_w.y {
        let mut x = x0;
        while x <= max_w.x {
            painter.circle_filled(t.to_screen(P::new(x, y)), 1.1, color);
            x += GRID_STEP;
        }
        y += GRID_STEP;
    }
}

/// A toolbar button with a vector-drawn icon (no icon font needed).
/// A toolbar button with a vector-drawn icon. `accent` tints icons that show a
/// colour (the highlighter); pass TRANSPARENT for the rest.
fn tool_button(ui: &mut Ui, tool: Tool, active: bool, accent: Color32) -> egui::Response {
    let (rect, resp) = ui.allocate_exact_size(Vec2::splat(32.0), Sense::click());
    let visuals = ui.style().interact(&resp);
    let bg = if active {
        ui.visuals().selection.bg_fill
    } else if resp.hovered() {
        visuals.bg_fill
    } else {
        Color32::TRANSPARENT
    };
    let fg = if active {
        ui.visuals().selection.stroke.color
    } else {
        visuals.fg_stroke.color
    };
    let p = ui.painter();
    p.rect_filled(rect, 6.0, bg);
    paint_tool_icon(p, rect.shrink(8.0), tool, fg, accent);
    if tool.has_dropdown() {
        // Small triangle in the corner: this button has a dropdown.
        let c = rect.right_bottom() - Vec2::new(3.0, 3.0);
        p.add(egui::Shape::convex_polygon(
            vec![c, c - Vec2::new(5.0, 0.0), c - Vec2::new(0.0, 5.0)],
            fg.linear_multiply(0.7),
            Stroke::NONE,
        ));
    }
    let key = format!("{:?}", tool.hotkey());
    resp.on_hover_text(format!("{} ({})", tool.name(), key))
}

fn paint_tool_icon(p: &egui::Painter, r: Rect, tool: Tool, color: Color32, accent: Color32) {
    let stroke = Stroke::new(1.8_f32, color);
    let at = |fx: f32, fy: f32| Pos2::new(r.min.x + r.width() * fx, r.min.y + r.height() * fy);
    match tool {
        Tool::Select => {
            let pts = vec![
                at(0.15, 0.05),
                at(0.15, 0.85),
                at(0.37, 0.65),
                at(0.52, 0.98),
                at(0.65, 0.92),
                at(0.50, 0.60),
                at(0.80, 0.58),
            ];
            p.add(egui::Shape::closed_line(pts.clone(), stroke));
            p.add(egui::Shape::convex_polygon(
                pts,
                color.linear_multiply(0.25),
                Stroke::NONE,
            ));
        }
        Tool::Pen => {
            let pts: Vec<Pos2> = (0..=16)
                .map(|i| {
                    let t = i as f32 / 16.0;
                    at(
                        t,
                        0.5 + 0.38 * (t * std::f32::consts::TAU * 0.9).sin() * (1.0 - 0.4 * t),
                    )
                })
                .collect();
            p.add(egui::Shape::line(pts, stroke));
        }
        Tool::Line => {
            p.line_segment([at(0.05, 0.95), at(0.95, 0.05)], stroke);
        }
        Tool::Dotted => {
            p.extend(egui::Shape::dashed_line(
                &[at(0.05, 0.95), at(0.95, 0.05)],
                stroke,
                2.4,
                2.6,
            ));
        }
        Tool::Arrow => {
            p.line_segment([at(0.05, 0.95), at(0.72, 0.28)], stroke);
            p.add(egui::Shape::convex_polygon(
                vec![at(0.95, 0.05), at(0.52, 0.22), at(0.78, 0.48)],
                color,
                Stroke::NONE,
            ));
        }
        Tool::Ellipse => {
            p.circle_stroke(r.center(), r.width() * 0.47, stroke);
        }
        Tool::Rect => {
            p.rect_stroke(r.shrink(1.0), 1.0, stroke);
        }
        Tool::Highlighter => {
            // Fat translucent trace in the pen colour with a thin ink line over it.
            let trace = if accent == Color32::TRANSPARENT {
                Color32::from_rgb(255, 225, 0)
            } else {
                accent
            };
            p.add(egui::Shape::line(
                vec![at(0.05, 0.62), at(0.95, 0.62)],
                Stroke::new(r.height() * 0.42, trace.linear_multiply(0.55)),
            ));
            p.line_segment([at(0.1, 0.62), at(0.9, 0.62)], Stroke::new(1.2_f32, color));
            // Marker body above.
            let body = vec![at(0.3, 0.05), at(0.7, 0.05), at(0.62, 0.38), at(0.38, 0.38)];
            p.add(egui::Shape::convex_polygon(
                body,
                color.linear_multiply(0.25),
                Stroke::new(1.2_f32, color),
            ));
        }
        Tool::Eraser => {
            // A tilted block eraser with a darker rubbing edge.
            let body = vec![
                at(0.05, 0.62),
                at(0.55, 0.05),
                at(0.95, 0.40),
                at(0.45, 0.97),
            ];
            p.add(egui::Shape::closed_line(body.clone(), stroke));
            let tip = vec![
                at(0.05, 0.62),
                at(0.27, 0.37),
                at(0.67, 0.72),
                at(0.45, 0.97),
            ];
            p.add(egui::Shape::convex_polygon(
                tip,
                color.linear_multiply(0.35),
                Stroke::NONE,
            ));
        }
    }
}

/// Does the shape touch the capsule `a`-`b` of radius `r`? (Sampled.)
fn capsule_hits(s: &Shape, a: P, b: P, r: f32) -> bool {
    let n = (a.dist(b) / (r * 0.5).max(0.5)).ceil().max(1.0) as usize;
    (0..=n).any(|i| {
        let t = i as f32 / n as f32;
        s.hit(a + (b - a).scale(t), r)
    })
}

/// Erase along the capsule `a`-`b`. Stroke mode cuts pen/highlighter strokes
/// (also inside placed images) and removes other shapes whose outline is
/// touched; Shape mode removes anything touched whole.
fn erase_in(
    shapes: Vec<Shape>,
    a: P,
    b: P,
    r: f32,
    mode: EraserMode,
    alloc: &mut dyn FnMut() -> u64,
    changed: &mut bool,
) -> Vec<Shape> {
    let capsule = BBox::from_corners(a, b).expand(r);
    let mut out = Vec::with_capacity(shapes.len());
    for mut s in shapes {
        if !s.bbox().intersects(&capsule) {
            out.push(s);
            continue;
        }
        let is_stroke = matches!(s.kind, Kind::Freehand { .. } | Kind::Highlight { .. });
        let is_group = matches!(s.kind, Kind::Group { .. });
        if mode == EraserMode::Stroke && is_group {
            if let Kind::Group { shapes: children } = &mut s.kind {
                let inner = std::mem::take(children);
                let kept = erase_in(inner, a, b, r, mode, alloc, changed);
                if kept.is_empty() {
                    *changed = true;
                    continue;
                }
                *children = kept;
            }
            out.push(s);
            continue;
        }
        if !capsule_hits(&s, a, b, r) {
            out.push(s);
            continue;
        }
        *changed = true;
        if mode == EraserMode::Stroke && is_stroke {
            let pieces = match &s.kind {
                Kind::Freehand { points } | Kind::Highlight { points } => {
                    erase_polyline(points, a, b, r)
                }
                _ => unreachable!(),
            };
            for (i, pts) in pieces.into_iter().enumerate() {
                let id = if i == 0 { s.id } else { alloc() };
                let kind = if matches!(s.kind, Kind::Highlight { .. }) {
                    Kind::Highlight { points: pts }
                } else {
                    Kind::Freehand { points: pts }
                };
                out.push(Shape {
                    id,
                    kind,
                    style: s.style,
                });
            }
        }
        // Everything else that was touched is dropped.
    }
    out
}

#[cfg(test)]
pub(super) mod tests {
    use super::*;
    pub use egui::{Event, RawInput};

    pub struct Harness {
        pub ctx: egui::Context,
        pub app: App,
        dir: PathBuf,
        modifiers: Modifiers,
    }

    impl Harness {
        pub fn new() -> Self {
            let dir = std::env::temp_dir().join(format!(
                "vt-ui-test-{}-{:?}",
                std::process::id(),
                std::thread::current().id()
            ));
            let _ = std::fs::create_dir_all(&dir);
            let ctx = egui::Context::default();
            let app =
                App::with_context(&ctx, dir.join("libraries.json"), dir.join("settings.json"));
            let mut h = Self {
                ctx,
                app,
                dir,
                modifiers: Modifiers::NONE,
            };
            h.frame(vec![]);
            h.frame(vec![]);
            h
        }

        pub fn frame(&mut self, events: Vec<Event>) {
            let input = RawInput {
                screen_rect: Some(Rect::from_min_size(Pos2::ZERO, Vec2::new(1280.0, 820.0))),
                events,
                modifiers: self.modifiers,
                ..Default::default()
            };
            let app = &mut self.app;
            let _ = self.ctx.run(input, |ctx| app.frame_ui(ctx));
        }

        pub fn key(&mut self, key: Key, modifiers: Modifiers) {
            self.frame(vec![Event::Key {
                key,
                physical_key: None,
                pressed: true,
                repeat: false,
                modifiers,
            }]);
            self.frame(vec![Event::Key {
                key,
                physical_key: None,
                pressed: false,
                repeat: false,
                modifiers,
            }]);
        }

        pub fn canvas_pos(&self, fx: f32, fy: f32) -> Pos2 {
            let r = self.app.canvas_rect;
            Pos2::new(r.min.x + r.width() * fx, r.min.y + r.height() * fy)
        }

        /// Press at `from`, move through intermediate points to `to`, release.
        pub fn drag(&mut self, from: Pos2, to: Pos2, modifiers: Modifiers) {
            self.modifiers = modifiers;
            self.frame(vec![Event::PointerMoved(from)]);
            self.frame(vec![Event::PointerButton {
                pos: from,
                button: PointerButton::Primary,
                pressed: true,
                modifiers,
            }]);
            for i in 1..=8 {
                let t = i as f32 / 8.0;
                let p = from + (to - from) * t;
                self.frame(vec![Event::PointerMoved(p)]);
            }
            self.frame(vec![Event::PointerButton {
                pos: to,
                button: PointerButton::Primary,
                pressed: false,
                modifiers,
            }]);
            self.frame(vec![]);
            self.modifiers = Modifiers::NONE;
        }

        pub fn click(&mut self, at: Pos2, modifiers: Modifiers) {
            self.frame(vec![Event::PointerMoved(at)]);
            self.frame(vec![Event::PointerButton {
                pos: at,
                button: PointerButton::Primary,
                pressed: true,
                modifiers,
            }]);
            self.frame(vec![Event::PointerButton {
                pos: at,
                button: PointerButton::Primary,
                pressed: false,
                modifiers,
            }]);
            self.frame(vec![]);
        }
    }

    impl Drop for Harness {
        fn drop(&mut self) {
            let _ = std::fs::remove_dir_all(&self.dir);
        }
    }

    #[test]
    fn draw_select_move_and_library_roundtrip() {
        let mut h = Harness::new();
        assert!(
            h.app.canvas_rect.width() > 400.0,
            "canvas should be laid out: {:?}",
            h.app.canvas_rect
        );

        // Draw a rectangle with the rect tool.
        h.key(Key::R, Modifiers::NONE);
        assert_eq!(h.app.tool, Tool::Rect);
        let (a, b) = (h.canvas_pos(0.2, 0.2), h.canvas_pos(0.4, 0.4));
        h.drag(a, b, Modifiers::NONE);
        assert_eq!(h.app.shapes.len(), 1, "rectangle should have been added");
        assert!(matches!(h.app.shapes[0].kind, Kind::Rect { .. }));

        // Draw an arrow and a freehand stroke.
        h.key(Key::A, Modifiers::NONE);
        h.drag(
            h.canvas_pos(0.5, 0.2),
            h.canvas_pos(0.7, 0.2),
            Modifiers::NONE,
        );
        h.key(Key::P, Modifiers::NONE);
        h.drag(
            h.canvas_pos(0.5, 0.5),
            h.canvas_pos(0.7, 0.6),
            Modifiers::NONE,
        );
        assert_eq!(h.app.shapes.len(), 3);
        assert!(h.app.dirty);

        // Select the rectangle by clicking its left edge, then move it.
        h.key(Key::V, Modifiers::NONE);
        let edge = Pos2::new(a.x, (a.y + b.y) * 0.5);
        h.click(edge, Modifiers::NONE);
        assert_eq!(
            h.app.selection.len(),
            1,
            "clicking the outline should select the rectangle"
        );
        let before = h.app.shapes[0].bbox();
        h.drag(edge, edge + Vec2::new(50.0, 30.0), Modifiers::NONE);
        let after = h.app.shapes[0].bbox();
        assert!(
            (after.min.x - before.min.x - 50.0).abs() < 2.0,
            "moved x: {} -> {}",
            before.min.x,
            after.min.x
        );
        assert!((after.min.y - before.min.y - 30.0).abs() < 2.0);

        // Box-select everything, group, ungroup.
        h.drag(
            h.canvas_pos(0.05, 0.05),
            h.canvas_pos(0.95, 0.95),
            Modifiers::NONE,
        );
        assert_eq!(h.app.selection.len(), 3);
        h.key(Key::G, Modifiers::COMMAND);
        assert_eq!(h.app.shapes.len(), 1);
        assert!(matches!(h.app.shapes[0].kind, Kind::Group { .. }));
        h.key(Key::G, Modifiers::COMMAND | Modifiers::SHIFT);
        assert_eq!(h.app.shapes.len(), 3);

        // Undo / redo.
        let n_undo = h.app.undo.len();
        h.key(Key::Z, Modifiers::COMMAND);
        assert_eq!(h.app.shapes.len(), 1);
        h.key(Key::Z, Modifiers::COMMAND | Modifiers::SHIFT);
        assert_eq!(h.app.shapes.len(), 3);
        assert_eq!(h.app.undo.len(), n_undo);

        // Add selection to the library through the dialog (Ctrl+L, then Add).
        h.key(Key::A, Modifiers::COMMAND);
        h.key(Key::L, Modifiers::COMMAND);
        assert!(matches!(h.app.dialog, Some(Dialog::AddToLibrary { .. })));
        if let Some(Dialog::AddToLibrary { name, .. }) = &mut h.app.dialog {
            *name = "Test block".into();
        }
        // Confirm from the dialog directly (clicking the button needs its position).
        let (name, lib) = match h.app.dialog.take() {
            Some(Dialog::AddToLibrary { name, lib }) => (name, lib),
            _ => unreachable!(),
        };
        h.app.add_selection_to_library(name, lib);
        assert_eq!(h.app.libs.libraries[0].items.len(), 1);
        assert_eq!(h.app.libs.libraries[0].items[0].name, "Test block");
        assert!(h.app.libs_path.exists(), "library should be persisted");

        // Search filtering and a second library.
        h.app.search = "block".into();
        h.frame(vec![]);
        h.app.search = "zzz".into();
        h.frame(vec![]);
        h.app.search.clear();
        h.app.libs.add_library("Icons");
        h.app.current_lib = 1;
        h.frame(vec![]);
        h.app.current_lib = 0;

        // Insert the library image back onto the canvas: it becomes one group.
        let item_id = h.app.libs.libraries[0].items[0].id;
        let center = h.app.visible_center_world();
        h.app.insert_library_item(0, item_id, center);
        h.frame(vec![]);
        assert_eq!(h.app.shapes.len(), 4);
        assert!(matches!(h.app.shapes[3].kind, Kind::Group { .. }));
        assert_eq!(h.app.selection.len(), 1);
        let gb = h.app.shapes[3].bbox();
        assert!(gb.center().dist(center) < 1.0);

        // Delete, zoom, status bar and the remaining dialogs all render without panicking.
        h.key(Key::Delete, Modifiers::NONE);
        assert_eq!(h.app.shapes.len(), 3);
        h.key(Key::Num1, Modifiers::COMMAND);
        h.key(Key::Num0, Modifiers::COMMAND);
        for d in [
            Dialog::NewLibrary { name: "x".into() },
            Dialog::RenameLibrary {
                lib: 0,
                name: "Main".into(),
            },
            Dialog::RenameItem {
                lib: 0,
                id: item_id,
                name: "n".into(),
            },
            Dialog::DeleteLibrary { lib: 1 },
            Dialog::About,
            Dialog::Confirm {
                message: "m".into(),
                pending: Pending::New,
            },
        ] {
            h.app.open_dialog(d);
            h.frame(vec![]);
            h.key(Key::Escape, Modifiers::NONE);
            assert!(h.app.dialog.is_none());
        }
        h.app.set_status("done", false);
        h.frame(vec![]);
    }

    #[test]
    fn shift_constrains_lines_and_squares() {
        let mut h = Harness::new();
        h.key(Key::L, Modifiers::NONE);
        let a = h.canvas_pos(0.2, 0.2);
        h.drag(a, a + Vec2::new(100.0, 20.0), Modifiers::SHIFT);
        let Kind::Line { a: p, b: q } = &h.app.shapes[0].kind else {
            panic!("expected line")
        };
        assert!(
            (q.y - p.y).abs() < 1e-3,
            "line should snap to horizontal: {:?}",
            h.app.shapes[0].kind
        );
        h.key(Key::R, Modifiers::NONE);
        h.drag(
            h.canvas_pos(0.5, 0.5),
            h.canvas_pos(0.5, 0.5) + Vec2::new(80.0, 30.0),
            Modifiers::SHIFT,
        );
        let b = h.app.shapes[1].bbox();
        assert!((b.width() - b.height()).abs() < 1e-3, "should be a square");
    }
}

#[cfg(test)]
mod settings_tests {
    use super::tests::{Event, Harness};
    use super::*;

    #[test]
    fn cursor_modes_render_and_settings_persist() {
        let mut h = Harness::new();
        h.key(Key::P, Modifiers::NONE);
        for mode in CursorMode::ALL {
            h.app.settings.cursor = mode;
            let p = h.canvas_pos(0.5, 0.5);
            h.frame(vec![Event::PointerMoved(p)]);
            h.drag(p, p + Vec2::new(40.0, 25.0), Modifiers::NONE);
        }
        assert_eq!(h.app.shapes.len(), 3);
        // Changing a setting writes the file; a fresh app loads it back.
        h.app.settings.show_grid = false;
        h.frame(vec![]);
        let reloaded = Settings::load(&h.app.settings_path);
        assert!(!reloaded.show_grid);
        assert_eq!(reloaded.cursor, CursorMode::Hidden);
    }
}

#[cfg(test)]
mod context_menu_tests {
    use super::tests::{Event, Harness};
    use super::*;

    #[test]
    fn right_click_selects_and_detach_restores_original_shapes() {
        let mut h = Harness::new();
        h.key(Key::R, Modifiers::NONE);
        h.drag(
            h.canvas_pos(0.2, 0.2),
            h.canvas_pos(0.4, 0.4),
            Modifiers::NONE,
        );
        h.key(Key::L, Modifiers::NONE);
        h.drag(
            h.canvas_pos(0.5, 0.2),
            h.canvas_pos(0.7, 0.3),
            Modifiers::NONE,
        );
        let original: Vec<Kind> = h.app.shapes.iter().map(|s| s.kind.clone()).collect();

        // Store both as a library image, then insert it: one group on the canvas.
        h.app.select_all();
        h.app.add_selection_to_library("pair".into(), 0);
        let id = h.app.libs.libraries[0].items[0].id;
        h.app.shapes.clear();
        let center = h.app.visible_center_world();
        h.app.insert_library_item(0, id, center);
        h.frame(vec![]);
        assert_eq!(h.app.shapes.len(), 1);
        h.app.selection.clear();

        // Right-click on the placed image selects it and opens the menu.
        let t = h.app.transform();
        let gb = h.app.shapes[0].bbox();
        let at = t.to_screen(gb.center());
        h.frame(vec![Event::PointerMoved(at)]);
        h.frame(vec![Event::PointerButton {
            pos: at,
            button: PointerButton::Secondary,
            pressed: true,
            modifiers: Modifiers::NONE,
        }]);
        h.frame(vec![Event::PointerButton {
            pos: at,
            button: PointerButton::Secondary,
            pressed: false,
            modifiers: Modifiers::NONE,
        }]);
        h.frame(vec![]);
        assert_eq!(h.app.selection.len(), 1);
        assert_eq!(h.app.tool, Tool::Select);

        // "Detach shapes" restores the two original shapes (same geometry, just translated).
        h.app.ungroup_selection();
        h.frame(vec![]);
        assert_eq!(h.app.shapes.len(), 2);
        assert_eq!(h.app.selection.len(), 2);
        for (orig, now) in original.iter().zip(h.app.shapes.iter()) {
            assert_eq!(
                std::mem::discriminant(orig),
                std::mem::discriminant(&now.kind)
            );
        }
        let (Kind::Rect { min: m0, max: x0 }, Kind::Rect { min: m1, max: x1 }) =
            (&original[0], &h.app.shapes[0].kind)
        else {
            panic!("expected rectangles")
        };
        assert!(
            ((x0.x - m0.x) - (x1.x - m1.x)).abs() < 1e-3,
            "size preserved"
        );
        assert!(
            ((x0.y - m0.y) - (x1.y - m1.y)).abs() < 1e-3,
            "size preserved"
        );

        // Reordering keeps all shapes and moves the selection to the back.
        h.app.selection = [h.app.shapes[1].id].into_iter().collect();
        let moved = h.app.shapes[1].id;
        h.app.reorder_selection(false);
        assert_eq!(h.app.shapes[0].id, moved);
        assert_eq!(h.app.shapes.len(), 2);
    }
}

#[cfg(test)]
mod highlighter_eraser_tests {
    use super::tests::Harness;
    use super::*;
    use crate::model::Cap;

    #[test]
    fn highlighter_draws_fat_translucent_strokes_with_the_active_pen() {
        let mut h = Harness::new();
        h.key(Key::H, Modifiers::NONE);
        assert_eq!(h.app.tool, Tool::Highlighter);
        h.app.settings.active_highlighter = 1; // green
        h.drag(
            h.canvas_pos(0.2, 0.5),
            h.canvas_pos(0.6, 0.5),
            Modifiers::NONE,
        );
        assert_eq!(h.app.shapes.len(), 1);
        let s = &h.app.shapes[0];
        assert!(matches!(s.kind, Kind::Highlight { .. }));
        assert_eq!(s.style.cap, Cap::Butt);
        assert_eq!(s.style.width, 18.0);
        assert_eq!(s.style.color.a, 102);
        assert_eq!(s.style.color.g, 220);
        // Highlights keep their own style: toolbar colour edits leave them alone.
        h.app.select_all();
        h.app.stroke_color = Color::rgb(1, 2, 3);
        h.app.apply_style_to_selection();
        assert_eq!(h.app.shapes[0].style.color.g, 220);
        // Settings window renders.
        h.app.settings_open = true;
        h.frame(vec![]);
        h.frame(vec![]);
        assert!(h.app.settings_open);
    }

    #[test]
    fn eraser_modes() {
        let mut h = Harness::new();
        // A horizontal pen stroke and a rectangle.
        h.key(Key::P, Modifiers::NONE);
        let (a, b) = (h.canvas_pos(0.2, 0.3), h.canvas_pos(0.6, 0.3));
        h.drag(a, b, Modifiers::NONE);
        h.key(Key::R, Modifiers::NONE);
        h.drag(
            h.canvas_pos(0.2, 0.5),
            h.canvas_pos(0.4, 0.7),
            Modifiers::NONE,
        );
        assert_eq!(h.app.shapes.len(), 2);

        // Stroke eraser: rubbing across the middle of the stroke splits it in two.
        h.key(Key::E, Modifiers::NONE);
        assert_eq!(h.app.tool, Tool::Eraser);
        h.app.settings.eraser_mode = EraserMode::Stroke;
        h.app.settings.eraser_radius = 6.0;
        let mid = Pos2::new((a.x + b.x) * 0.5, a.y);
        h.drag(
            mid - Vec2::new(0.0, 30.0),
            mid + Vec2::new(0.0, 30.0),
            Modifiers::NONE,
        );
        let strokes = h
            .app
            .shapes
            .iter()
            .filter(|s| matches!(s.kind, Kind::Freehand { .. }))
            .count();
        assert_eq!(
            strokes,
            2,
            "stroke should be split: {:?}",
            h.app.shapes.iter().map(|s| s.bbox()).collect::<Vec<_>>()
        );
        assert_eq!(h.app.shapes.len(), 3);
        let undo_len = h.app.undo.len();
        // Rubbing empty space changes nothing and costs no undo step.
        h.drag(
            h.canvas_pos(0.8, 0.8),
            h.canvas_pos(0.9, 0.9),
            Modifiers::NONE,
        );
        assert_eq!(h.app.undo.len(), undo_len);
        // Undo restores the single stroke.
        h.key(Key::Z, Modifiers::COMMAND);
        assert_eq!(h.app.shapes.len(), 2);

        // Shape eraser: a click on the rectangle outline removes it whole.
        h.app.settings.eraser_mode = EraserMode::Shape;
        let edge = Pos2::new(h.canvas_pos(0.2, 0.5).x, h.canvas_pos(0.2, 0.6).y);
        h.click(edge, Modifiers::NONE);
        assert_eq!(h.app.shapes.len(), 1);
        assert!(matches!(h.app.shapes[0].kind, Kind::Freehand { .. }));

        // Area eraser: only shapes fully inside the box go.
        h.app.settings.eraser_mode = EraserMode::Area;
        h.drag(
            h.canvas_pos(0.1, 0.2),
            h.canvas_pos(0.4, 0.4),
            Modifiers::NONE,
        ); // covers half the stroke
        assert_eq!(
            h.app.shapes.len(),
            1,
            "partially covered stroke must survive"
        );
        h.drag(
            h.canvas_pos(0.1, 0.2),
            h.canvas_pos(0.7, 0.4),
            Modifiers::NONE,
        );
        assert!(h.app.shapes.is_empty());
    }

    #[test]
    fn stroke_eraser_edits_inside_placed_images() {
        let mut h = Harness::new();
        h.key(Key::P, Modifiers::NONE);
        let (a, b) = (h.canvas_pos(0.2, 0.3), h.canvas_pos(0.6, 0.3));
        h.drag(a, b, Modifiers::NONE);
        h.app.select_all();
        h.app.group_selection(); // can't group one shape, so make a group manually
        let inner = std::mem::take(&mut h.app.shapes);
        h.app.shapes.push(Shape {
            id: 999,
            kind: Kind::Group { shapes: inner },
            style: Style::default(),
        });
        h.key(Key::E, Modifiers::NONE);
        h.app.settings.eraser_mode = EraserMode::Stroke;
        h.app.settings.eraser_radius = 6.0;
        let mid = Pos2::new((a.x + b.x) * 0.5, a.y);
        h.drag(
            mid - Vec2::new(0.0, 30.0),
            mid + Vec2::new(0.0, 30.0),
            Modifiers::NONE,
        );
        assert_eq!(h.app.shapes.len(), 1, "group stays a single object");
        let Kind::Group { shapes } = &h.app.shapes[0].kind else {
            panic!("expected group")
        };
        assert_eq!(shapes.len(), 2, "stroke inside the image was split");
    }
}

#[cfg(test)]
mod resize_tests {
    use super::tests::Harness;
    use super::*;

    #[test]
    fn shift_drag_resizes_the_selection_about_the_opposite_corner() {
        let mut h = Harness::new();
        h.key(Key::R, Modifiers::NONE);
        let (a, b) = (h.canvas_pos(0.2, 0.2), h.canvas_pos(0.4, 0.4));
        h.drag(a, b, Modifiers::NONE);
        h.key(Key::L, Modifiers::NONE);
        h.drag(
            h.canvas_pos(0.2, 0.45),
            h.canvas_pos(0.4, 0.45),
            Modifiers::NONE,
        );
        h.key(Key::V, Modifiers::NONE);
        h.app.select_all();
        let before = shapes_bbox(&h.app.shapes).unwrap();
        let t = h.app.transform();

        // Grab the rectangle's right edge (nearest the selection's top-right corner)
        // and shift-drag outwards: the opposite corner, bottom-left, stays put.
        let grab = Pos2::new(b.x, (a.y + b.y) * 0.5);
        let anchor_world = P::new(before.min.x, before.max.y);
        let anchor = t.to_screen(anchor_world);
        let d0 = grab.distance(anchor);
        let to = anchor + (grab - anchor) * 1.5;
        h.drag(grab, to, Modifiers::SHIFT);
        assert!(h.app.drag.is_none());
        let after = shapes_bbox(&h.app.shapes).unwrap();
        let after_anchor = P::new(after.min.x, after.max.y);
        assert!(
            after_anchor.dist(anchor_world) < 1.0,
            "anchor moved: {:?} -> {:?}",
            anchor_world,
            after_anchor
        );
        let f = after.width() / before.width();
        assert!((f - 1.5).abs() < 0.1, "scale factor {f}, grab dist {d0}");
        assert!((after.height() / before.height() - 1.5).abs() < 0.1);
        assert_eq!(
            h.app.shapes.len(),
            2,
            "both selected shapes are resized together"
        );
        assert!(
            (h.app.shapes[0].style.width - 2.5 * 1.5).abs() < 0.2,
            "stroke scales too"
        );

        // Plain drag still moves; undo restores the original size.
        h.key(Key::Z, Modifiers::COMMAND);
        let restored = shapes_bbox(&h.app.shapes).unwrap();
        assert!((restored.width() - before.width()).abs() < 1e-3);
    }
}

#[cfg(test)]
mod preview_tests {
    //! `VT_PREVIEW_PATH=preview.png cargo test preview_screenshot` renders the
    //! real UI with a demo scene through the software rasteriser.
    use super::*;
    use crate::model::Cap;

    fn rect(id: u64, x: f32, y: f32, w: f32, h: f32, fill: Color) -> Shape {
        Shape {
            id,
            kind: Kind::Rect {
                min: P::new(x, y),
                max: P::new(x + w, y + h),
            },
            style: Style {
                color: Color::rgb(40, 40, 60),
                width: 2.5,
                fill: Some(fill),
                cap: Cap::Round,
            },
        }
    }
    fn arrow(id: u64, a: P, b: P) -> Shape {
        Shape {
            id,
            kind: Kind::Arrow { a, b },
            style: Style {
                width: 2.5,
                ..Style::default()
            },
        }
    }

    impl App {
        fn load_demo(&mut self) {
            let blue = Color::rgb(219, 234, 254);
            let green = Color::rgb(220, 252, 231);
            let pink = Color::rgb(252, 231, 243);
            let amber = Color::rgb(254, 243, 199);
            let mut shapes = vec![
                Shape {
                    id: 1,
                    kind: Kind::Ellipse {
                        min: P::new(380.0, 240.0),
                        max: P::new(580.0, 360.0),
                    },
                    style: Style {
                        color: Color::rgb(180, 83, 9),
                        width: 3.0,
                        fill: Some(amber),
                        cap: Cap::Round,
                    },
                },
                rect(2, 60.0, 70.0, 200.0, 90.0, blue),
                rect(3, 700.0, 70.0, 200.0, 90.0, green),
                rect(4, 60.0, 440.0, 200.0, 90.0, pink),
                rect(5, 700.0, 440.0, 200.0, 90.0, blue),
                arrow(6, P::new(260.0, 115.0), P::new(395.0, 255.0)),
                arrow(7, P::new(700.0, 115.0), P::new(565.0, 255.0)),
                arrow(8, P::new(260.0, 485.0), P::new(395.0, 345.0)),
                arrow(9, P::new(565.0, 345.0), P::new(700.0, 485.0)),
                Shape {
                    id: 10,
                    kind: Kind::Dotted {
                        a: P::new(160.0, 160.0),
                        b: P::new(160.0, 440.0),
                    },
                    style: Style {
                        color: Color::rgb(107, 114, 128),
                        width: 2.0,
                        ..Style::default()
                    },
                },
                Shape {
                    id: 11,
                    kind: Kind::Highlight {
                        points: vec![
                            P::new(712.0, 486.0),
                            P::new(800.0, 484.0),
                            P::new(890.0, 486.0),
                        ],
                    },
                    style: crate::settings::default_highlighters()[0].style(),
                },
                Shape {
                    id: 12,
                    kind: Kind::Freehand {
                        points: (0..=40)
                            .map(|i| {
                                let t = i as f32 / 40.0;
                                let ang = t * std::f32::consts::TAU * 1.05 - 1.2;
                                P::new(800.0 + 125.0 * ang.cos(), 115.0 + 62.0 * ang.sin())
                            })
                            .collect(),
                    },
                    style: Style {
                        color: Color::rgb(220, 38, 38),
                        width: 2.5,
                        ..Style::default()
                    },
                },
                Shape {
                    id: 13,
                    kind: Kind::Freehand {
                        points: (0..=60)
                            .map(|i| {
                                let t = i as f32 / 60.0;
                                P::new(
                                    300.0 + t * 320.0,
                                    600.0 + 18.0 * (t * 14.0).sin() * (1.0 - t * 0.6),
                                )
                            })
                            .collect(),
                    },
                    style: Style {
                        color: Color::rgb(30, 64, 175),
                        width: 3.0,
                        ..Style::default()
                    },
                },
            ];
            // Library: a few reusable blocks; place one on the canvas as a group.
            let lib = &mut self.libs.libraries[0];
            let mk = |id: u64, name: &str, shapes: Vec<Shape>| {
                LibraryItem::from_shapes(id, name, shapes).unwrap()
            };
            lib.items.push(mk(
                100,
                "Process",
                vec![
                    rect(1, 0.0, 0.0, 120.0, 60.0, blue),
                    arrow(2, P::new(120.0, 30.0), P::new(170.0, 30.0)),
                ],
            ));
            lib.items.push(mk(
                101,
                "Decision",
                vec![Shape {
                    id: 1,
                    kind: Kind::Ellipse {
                        min: P::new(0.0, 0.0),
                        max: P::new(110.0, 70.0),
                    },
                    style: Style {
                        fill: Some(amber),
                        width: 2.5,
                        ..Style::default()
                    },
                }],
            ));
            lib.items.push(mk(
                102,
                "Note",
                vec![
                    rect(1, 0.0, 0.0, 100.0, 80.0, pink),
                    Shape {
                        id: 2,
                        kind: Kind::Line {
                            a: P::new(12.0, 24.0),
                            b: P::new(88.0, 24.0),
                        },
                        style: Style::default(),
                    },
                    Shape {
                        id: 3,
                        kind: Kind::Line {
                            a: P::new(12.0, 42.0),
                            b: P::new(70.0, 42.0),
                        },
                        style: Style::default(),
                    },
                    Shape {
                        id: 4,
                        kind: Kind::Line {
                            a: P::new(12.0, 60.0),
                            b: P::new(80.0, 60.0),
                        },
                        style: Style::default(),
                    },
                ],
            ));
            lib.items.push(mk(
                103,
                "Cycle",
                vec![
                    arrow(1, P::new(0.0, 0.0), P::new(80.0, 0.0)),
                    arrow(2, P::new(80.0, 10.0), P::new(0.0, 10.0)),
                ],
            ));
            self.libs.add_library("Flowchart");
            let placed = self.libs.libraries[0].items[2].clone();
            let mut inner = placed.shapes.clone();
            inner
                .iter_mut()
                .for_each(|s| s.translate(P::new(410.0, 440.0)));
            shapes.push(Shape {
                id: 20,
                kind: Kind::Group { shapes: inner },
                style: Style::default(),
            });
            self.shapes = shapes;
            self.next_id = 100;
            self.selection = [1u64].into_iter().collect();
            self.tool = Tool::Select;
            self.pan = Vec2::new(60.0, 40.0);
        }
    }

    #[test]
    fn preview_screenshot() {
        let Ok(path) = std::env::var("VT_PREVIEW_PATH") else {
            return;
        };
        let (w, h) = (1280usize, 820usize);
        // A fresh context: the rasteriser must see the first (full) font-atlas
        // upload, so no warm-up frames may run before it exists.
        let dir = std::env::temp_dir().join(format!("vt-preview-{}", std::process::id()));
        let _ = std::fs::create_dir_all(&dir);
        let ctx = egui::Context::default();
        let mut app =
            App::with_context(&ctx, dir.join("libraries.json"), dir.join("settings.json"));
        app.load_demo();
        let mut raster = crate::preview::Rasterizer::default();
        let mut png = Vec::new();
        for _ in 0..4 {
            let input = egui::RawInput {
                screen_rect: Some(Rect::from_min_size(
                    Pos2::ZERO,
                    Vec2::new(w as f32, h as f32),
                )),
                ..Default::default()
            };
            let out = ctx.run(input, |ctx| app.frame_ui(ctx));
            let buf = raster.render(&ctx, out, w, h);
            png = crate::preview::encode_png(buf, w, h);
        }
        std::fs::write(&path, png).unwrap();
        let _ = std::fs::remove_dir_all(dir);
    }
}
