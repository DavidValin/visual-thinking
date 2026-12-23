//! Application state, messages and update logic.

use crate::export;
use crate::library::{libraries_path, Libraries, Library, LibraryItem, LIBRARY_EXT};
use crate::model::{erase_polyline, shapes_bbox, BBox, Color, Kind, Shape, Style, P};
use crate::render::Transform;
use crate::settings::{
    default_highlighters, settings_path, CursorMode, EraserMode, HighlighterPen, Settings,
};
use iced::keyboard::{self, key::Named, Key, Modifiers};
use iced::widget::canvas;
use iced::{mouse, Point, Rectangle, Size, Subscription, Task, Vector};
use std::cell::Cell;
use std::collections::HashSet;
use std::path::PathBuf;
use std::time::{Duration, Instant};

pub const MAX_UNDO: usize = 100;
pub const GRID_STEP: f32 = 32.0;
pub const MIN_ZOOM: f32 = 0.1;
pub const MAX_ZOOM: f32 = 8.0;
pub const DOC_EXT: &str = "vthink";
/// Layout constants shared with the view so overlays can be positioned.
pub const LIBRARY_PANEL_WIDTH: f32 = 260.0;
pub const MENU_BAR_HEIGHT: f32 = 30.0;
pub const TOOL_STRIP_HEIGHT: f32 = 46.0;
pub const TOOL_BUTTON_STEP: f32 = 36.0;
pub const DIALOG_INPUT_ID: &str = "dialog-input";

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
    pub const ALL: [Tool; 9] = [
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

    pub fn name(self) -> &'static str {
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

    pub fn hotkey(self) -> &'static str {
        match self {
            Tool::Select => "v",
            Tool::Pen => "p",
            Tool::Highlighter => "h",
            Tool::Line => "l",
            Tool::Dotted => "d",
            Tool::Arrow => "a",
            Tool::Ellipse => "o",
            Tool::Rect => "r",
            Tool::Eraser => "e",
        }
    }

    pub fn hint(self) -> &'static str {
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

    pub fn has_dropdown(self) -> bool {
        matches!(self, Tool::Highlighter | Tool::Eraser)
    }

    pub fn index(self) -> usize {
        Tool::ALL.iter().position(|t| *t == self).unwrap_or(0)
    }
}

#[derive(Debug)]
pub enum Drag {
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
    Pan {
        last: Point,
    },
}

#[derive(Debug, Clone, Copy)]
pub struct Press {
    pub start: P,
    pub start_screen: Point,
    pub button: mouse::Button,
    pub moved: bool,
}

#[derive(Clone, Copy, PartialEq, Eq, Debug)]
pub enum Pending {
    New,
    Open,
}

#[derive(Clone, Debug, PartialEq)]
pub enum Dialog {
    AddToLibrary { name: String, lib: usize },
    NewLibrary { name: String },
    RenameLibrary { lib: usize, name: String },
    RenameItem { lib: usize, id: u64, name: String },
    DeleteLibrary { lib: usize },
    Confirm { message: String, pending: Pending },
    About,
}

#[derive(Clone, Copy, PartialEq, Eq, Debug)]
pub enum MenuId {
    File,
    Edit,
    View,
    Help,
    Library,
}

#[derive(Clone, Copy, PartialEq, Debug)]
pub enum ColorTarget {
    Stroke,
    Fill,
    Pen(usize),
}

/// Transient popups drawn above everything: menus, dropdowns, pickers.
#[derive(Clone, PartialEq, Debug)]
pub enum Overlay {
    Menu(MenuId),
    ToolDropdown(Tool),
    /// Canvas context menu at a window position.
    Context(Point),
    /// Library item menu at a window position.
    ItemMenu(u64, Point),
    ColorPicker(ColorTarget, Point),
}

#[derive(Clone, Copy, PartialEq, Eq, Debug)]
pub enum MenuAction {
    New,
    Open,
    Save,
    SaveAs,
    ExportPng,
    ExportPdf,
    ImportLibrary,
    ExportLibrary,
    Quit,
    Undo,
    Redo,
    SelectAll,
    Duplicate,
    Delete,
    Group,
    Ungroup,
    AddToLibrary,
    Settings,
    ZoomFit,
    ZoomReset,
    ZoomIn,
    ZoomOut,
    ToggleGrid,
    About,
    BringFront,
    SendBack,
    NewLibrary,
    RenameLibrary,
    DeleteLibrary,
}

#[derive(Clone, Debug)]
pub enum CanvasEvent {
    Press(mouse::Button, Point),
    Move(Point),
    Release(mouse::Button, Point),
    /// Scroll delta in pixels and the pointer position.
    Scroll(f32, f32, Point),
    Leave,
}

#[derive(Clone, Debug)]
pub enum LibMsg {
    Select(usize),
    Search(String),
    ItemPressed(u64),
    Insert(u64),
    Rename(u64),
    Delete(u64),
}

#[derive(Clone, Debug)]
pub enum DialogMsg {
    Name(String),
    Lib(usize),
    Confirm,
    Cancel,
}

#[derive(Clone, Debug)]
pub enum SettingsMsg {
    Cursor(CursorMode),
    DotSize(f32),
    Grid(bool),
    PngScale(f32),
    PenName(usize, String),
    PenOpacity(usize, f32),
    PenWidth(usize, f32),
    RemovePen(usize),
    AddPen,
    RestorePens,
    EraserMode(EraserMode),
    EraserRadius(f32),
    Close,
}

#[derive(Clone, Debug)]
pub enum Message {
    /// Canvas input, with the canvas bounds in window coordinates.
    Canvas(Rectangle, CanvasEvent),
    KeyPressed(Key, Modifiers),
    KeyReleased(Key),
    ModifiersChanged(Modifiers),
    /// Pointer position in window coordinates (for drags and popups).
    PointerMoved(Point),
    PointerReleased,
    SelectTool(Tool),
    SetStrokeWidth(f32),
    SetFillEnabled(bool),
    SetFillAlpha(f32),
    PickColor(Color),
    OpenOverlay(Overlay),
    CloseOverlay,
    Menu(MenuAction),
    SelectPen(usize),
    SelectEraser(EraserMode),
    Lib(LibMsg),
    Dialog(DialogMsg),
    Settings(SettingsMsg),
    Tick,
    Noop,
}

pub struct App {
    pub shapes: Vec<Shape>,
    pub next_id: u64,
    pub undo: Vec<Vec<Shape>>,
    pub redo: Vec<Vec<Shape>>,
    pub dirty: bool,
    pub doc_path: Option<PathBuf>,

    pub tool: Tool,
    pub stroke_color: Color,
    pub stroke_width: f32,
    pub fill_enabled: bool,
    pub fill_color: Color,

    pub selection: HashSet<u64>,
    pub drag: Option<Drag>,
    pub press: Option<Press>,
    pub last_click: Option<(Instant, Point)>,
    /// Screen offset of the world origin, relative to the canvas top-left.
    pub pan: Vector,
    pub zoom: f32,
    /// Canvas bounds in window coordinates.
    pub canvas_rect: Rectangle,
    /// Pointer position over the canvas (canvas-local), if any.
    pub hover: Option<Point>,
    /// Last known pointer position in window coordinates.
    pub pointer_window: Point,
    pub modifiers: Modifiers,
    pub space_down: bool,

    pub libs: Libraries,
    pub libs_path: PathBuf,
    pub current_lib: usize,
    pub search: String,
    pub lib_drag: Option<(usize, u64)>,
    pub lib_drag_start: Point,
    pub lib_drag_active: bool,

    pub dialog: Option<Dialog>,
    pub overlay: Option<Overlay>,
    pub settings_open: bool,
    pub status: Option<(String, Instant, bool)>,

    pub settings: Settings,
    pub settings_path: PathBuf,
    saved_settings: Settings,
    style_undo_pushed: bool,
    erase_undo_pushed: bool,

    /// Cached static layer (grid + shapes); rebuilt when `doc_version` changes.
    pub cache: canvas::Cache,
    pub doc_version: u64,
    pub cached_version: Cell<u64>,
}

impl App {
    pub fn new() -> Self {
        Self::with_paths(libraries_path(), settings_path())
    }

    pub fn with_paths(libs_path: PathBuf, settings_path: PathBuf) -> Self {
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
            tool: Tool::Pen,
            stroke_color: Color::BLACK,
            stroke_width: 2.5,
            fill_enabled: false,
            fill_color: Color::rgba(120, 170, 255, 90),
            selection: HashSet::new(),
            drag: None,
            press: None,
            last_click: None,
            pan: Vector::new(40.0, 40.0),
            zoom: 1.0,
            canvas_rect: Rectangle::new(
                Point::new(LIBRARY_PANEL_WIDTH, MENU_BAR_HEIGHT + TOOL_STRIP_HEIGHT),
                Size::new(1000.0, 700.0),
            ),
            hover: None,
            pointer_window: Point::ORIGIN,
            modifiers: Modifiers::default(),
            space_down: false,
            libs,
            libs_path,
            current_lib: 0,
            search: String::new(),
            lib_drag: None,
            lib_drag_start: Point::ORIGIN,
            lib_drag_active: false,
            dialog: None,
            overlay: None,
            settings_open: false,
            status,
            saved_settings: settings.clone(),
            settings,
            settings_path,
            style_undo_pushed: false,
            erase_undo_pushed: false,
            cache: canvas::Cache::new(),
            doc_version: 1,
            cached_version: Cell::new(0),
        }
    }

    pub fn title(&self) -> String {
        format!(
            "{}{} – Visual Thinking",
            self.doc_name(),
            if self.dirty { " •" } else { "" }
        )
    }

    pub fn subscription(&self) -> Subscription<Message> {
        let events = iced::event::listen_with(global_event);
        let tick = if self.status.is_some() {
            iced::time::every(Duration::from_millis(500)).map(|_| Message::Tick)
        } else {
            Subscription::none()
        };
        Subscription::batch([events, tick])
    }

    // ------------------------------------------------------------ helpers --

    fn touch(&mut self) {
        self.doc_version = self.doc_version.wrapping_add(1);
    }

    fn alloc_id(&mut self) -> u64 {
        let id = self.next_id;
        self.next_id += 1;
        id
    }

    pub fn transform(&self) -> Transform {
        Transform {
            origin: Point::new(self.pan.x, self.pan.y),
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

    pub fn set_status(&mut self, msg: impl Into<String>, is_error: bool) {
        self.status = Some((msg.into(), Instant::now(), is_error));
    }

    fn push_undo(&mut self) {
        self.undo.push(self.shapes.clone());
        if self.undo.len() > MAX_UNDO {
            self.undo.remove(0);
        }
        self.redo.clear();
        self.dirty = true;
        self.touch();
    }

    pub fn undo(&mut self) {
        if let Some(prev) = self.undo.pop() {
            let cur = std::mem::replace(&mut self.shapes, prev);
            self.redo.push(cur);
            self.prune_selection();
            self.dirty = true;
            self.touch();
        }
    }

    pub fn redo(&mut self) {
        if let Some(next) = self.redo.pop() {
            let cur = std::mem::replace(&mut self.shapes, next);
            self.undo.push(cur);
            self.prune_selection();
            self.dirty = true;
            self.touch();
        }
    }

    fn prune_selection(&mut self) {
        let ids: HashSet<u64> = self.shapes.iter().map(|s| s.id).collect();
        self.selection.retain(|id| ids.contains(id));
    }

    pub fn hit_test(&self, p: P, tol: f32) -> Option<u64> {
        self.shapes
            .iter()
            .rev()
            .find(|s| s.hit(p, tol))
            .map(|s| s.id)
    }

    pub fn hit_tolerance(&self) -> f32 {
        6.0 / self.zoom
    }

    pub fn selected_shapes(&self) -> Vec<Shape> {
        self.shapes
            .iter()
            .filter(|s| self.selection.contains(&s.id))
            .cloned()
            .collect()
    }

    pub fn selection_has_group(&self) -> bool {
        self.shapes
            .iter()
            .any(|s| self.selection.contains(&s.id) && matches!(s.kind, Kind::Group { .. }))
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

    pub fn delete_selection(&mut self) {
        if self.selection.is_empty() {
            return;
        }
        self.push_undo();
        let sel = std::mem::take(&mut self.selection);
        self.shapes.retain(|s| !sel.contains(&s.id));
    }

    pub fn duplicate_selection(&mut self) {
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

    pub fn group_selection(&mut self) {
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

    pub fn ungroup_selection(&mut self) {
        if !self.selection_has_group() {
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

    pub fn select_all(&mut self) {
        self.selection = self.shapes.iter().map(|s| s.id).collect();
    }

    /// Move the selected shapes to the top (`front`) or bottom of the draw order.
    pub fn reorder_selection(&mut self, front: bool) {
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

    pub fn reset_view(&mut self) {
        self.zoom = 1.0;
        self.pan = Vector::new(40.0, 40.0);
        self.touch();
    }

    pub fn zoom_to_fit(&mut self) {
        let Some(bb) = shapes_bbox(&self.shapes) else {
            self.reset_view();
            return;
        };
        let bb = bb.expand(40.0);
        let size = self.canvas_rect.size();
        if size.width <= 0.0 || size.height <= 0.0 {
            return;
        }
        let zoom = (size.width / bb.width().max(1.0))
            .min(size.height / bb.height().max(1.0))
            .clamp(MIN_ZOOM, 4.0);
        let c = bb.center();
        self.zoom = zoom;
        self.pan = Vector::new(
            size.width * 0.5 - c.x * zoom,
            size.height * 0.5 - c.y * zoom,
        );
        self.touch();
    }

    /// Zoom about a canvas-local anchor point.
    pub fn zoom_by(&mut self, factor: f32, anchor: Point) {
        let new_zoom = (self.zoom * factor).clamp(MIN_ZOOM, MAX_ZOOM);
        let origin = Point::new(self.pan.x, self.pan.y);
        let ratio = new_zoom / self.zoom;
        let new_origin = Point::new(
            anchor.x - (anchor.x - origin.x) * ratio,
            anchor.y - (anchor.y - origin.y) * ratio,
        );
        self.pan = Vector::new(new_origin.x, new_origin.y);
        self.zoom = new_zoom;
        self.touch();
    }

    fn canvas_center(&self) -> Point {
        let s = self.canvas_rect.size();
        Point::new(s.width * 0.5, s.height * 0.5)
    }

    pub fn visible_center_world(&self) -> P {
        self.transform().to_world(self.canvas_center())
    }

    // ----------------------------------------------------------- library --

    fn save_libs(&mut self) {
        if let Err(e) = self.libs.save(&self.libs_path) {
            self.set_status(format!("Could not save libraries: {e}"), true);
        }
    }

    pub fn add_selection_to_library(&mut self, name: String, lib: usize) {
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

    pub fn insert_library_item(&mut self, lib: usize, id: u64, center: P) {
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

    // ---------------------------------------------------------- document --

    pub fn doc_name(&self) -> String {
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
        self.press = None;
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
            self.dialog = Some(Dialog::Confirm {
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

    // ------------------------------------------------------------ style --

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
    pub fn apply_style_to_selection(&mut self) {
        if self.selection.is_empty() {
            return;
        }
        let (color, width, fill_enabled, fill_color) = (
            self.stroke_color,
            self.stroke_width,
            self.fill_enabled,
            self.fill_color,
        );
        let new_style = |s: &Shape| -> Style {
            let fill = match s.kind {
                Kind::Rect { .. } | Kind::Ellipse { .. } if fill_enabled => Some(fill_color),
                _ => None,
            };
            Style {
                color,
                width,
                fill,
                ..s.style
            }
        };
        let changed = self.shapes.iter().any(|s| {
            self.selection.contains(&s.id)
                && !matches!(s.kind, Kind::Group { .. } | Kind::Highlight { .. })
                && s.style != new_style(s)
        });
        if !changed {
            return;
        }
        if !self.style_undo_pushed {
            self.push_undo();
            self.style_undo_pushed = true;
        }
        self.touch();
        for s in self
            .shapes
            .iter_mut()
            .filter(|s| self.selection.contains(&s.id))
        {
            if matches!(s.kind, Kind::Group { .. } | Kind::Highlight { .. }) {
                continue;
            }
            s.style = new_style(s);
        }
    }

    // ------------------------------------------------------------ eraser --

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
            self.touch();
            self.prune_selection();
        }
    }

    // ------------------------------------------------------- canvas input --

    fn canvas_event(&mut self, bounds: Rectangle, ev: CanvasEvent) {
        if self.canvas_rect != bounds {
            self.canvas_rect = bounds;
        }
        if self.dialog.is_some() || self.settings_open {
            return;
        }
        match ev {
            CanvasEvent::Leave => self.hover = None,
            CanvasEvent::Move(pos) => {
                self.hover = Some(pos);
                self.on_move(pos);
            }
            CanvasEvent::Press(button, pos) => {
                // Touch contacts press without a preceding move.
                self.hover = Some(pos);
                self.on_press(button, pos);
            }
            CanvasEvent::Release(button, pos) => self.on_release(button, pos),
            CanvasEvent::Scroll(dx, dy, pos) => {
                if self.modifiers.command() || self.modifiers.control() {
                    let factor = (1.0 + dy / 300.0).clamp(0.5, 2.0);
                    self.zoom_by(factor, pos);
                } else {
                    self.pan += Vector::new(dx, dy);
                    self.touch();
                }
            }
        }
    }

    fn on_press(&mut self, button: mouse::Button, pos: Point) {
        self.overlay = None;
        let world = self.transform().to_world(pos);
        let press = Press {
            start: world,
            start_screen: pos,
            button,
            moved: false,
        };
        match button {
            mouse::Button::Middle | mouse::Button::Right => {
                self.drag = Some(Drag::Pan { last: pos });
                self.press = Some(press);
            }
            mouse::Button::Left if self.space_down => {
                self.drag = Some(Drag::Pan { last: pos });
                self.press = Some(press);
            }
            mouse::Button::Left => {
                self.press = Some(press);
                match self.tool {
                    Tool::Select => {}
                    Tool::Eraser => self.eraser_press(world),
                    tool => {
                        let id = self.alloc_id();
                        let style = self.current_style(tool);
                        let kind = match tool {
                            Tool::Pen => Kind::Freehand {
                                points: vec![world],
                            },
                            Tool::Highlighter => Kind::Highlight {
                                points: vec![world],
                            },
                            Tool::Line => Kind::Line { a: world, b: world },
                            Tool::Dotted => Kind::Dotted { a: world, b: world },
                            Tool::Arrow => Kind::Arrow { a: world, b: world },
                            Tool::Ellipse => Kind::Ellipse {
                                min: world,
                                max: world,
                            },
                            Tool::Rect => Kind::Rect {
                                min: world,
                                max: world,
                            },
                            Tool::Select | Tool::Eraser => unreachable!(),
                        };
                        self.selection.clear();
                        self.drag = Some(Drag::Drawing(Shape { id, kind, style }));
                    }
                }
            }
            _ => {}
        }
    }

    fn eraser_press(&mut self, world: P) {
        let mode = self.settings.eraser_mode;
        let r = self.settings.eraser_radius.max(1.0);
        if mode == EraserMode::Area {
            self.drag = Some(Drag::EraseArea {
                start: world,
                current: world,
            });
        } else {
            self.erase_undo_pushed = false;
            self.drag = Some(Drag::Erasing { last: world });
            self.erase_along(world, world, r, mode);
        }
    }

    /// Select-tool drag start: decide between moving, scaling and box-select.
    fn begin_select_drag(&mut self, start: P) {
        let tol = self.hit_tolerance();
        let shift = self.modifiers.shift();
        match self.hit_test(start, tol) {
            Some(id) if shift && self.selection.contains(&id) => {
                let original = self.selected_shapes();
                if let Some(bb) = shapes_bbox(&original) {
                    let corners = [
                        bb.min,
                        P::new(bb.max.x, bb.min.y),
                        bb.max,
                        P::new(bb.min.x, bb.max.y),
                    ];
                    let nearest = (0..4)
                        .min_by(|&i, &j| start.dist(corners[i]).total_cmp(&start.dist(corners[j])))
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

    fn on_move(&mut self, pos: Point) {
        let Some(mut press) = self.press else { return };
        let world = self.transform().to_world(pos);
        if let Some(Drag::Pan { last }) = &mut self.drag {
            let d = pos - *last;
            *last = pos;
            self.pan += d;
            press.moved = true;
            self.press = Some(press);
            self.touch();
            return;
        }
        if !press.moved {
            if press.start_screen.distance(pos) < 3.0 {
                return;
            }
            press.moved = true;
            self.press = Some(press);
            if self.tool == Tool::Select && press.button == mouse::Button::Left {
                self.begin_select_drag(press.start);
            }
        }
        let shift = self.modifiers.shift();
        let r = self.settings.eraser_radius.max(1.0);
        let mode = self.settings.eraser_mode;
        let mut erase_step = None;
        match &mut self.drag {
            Some(Drag::Drawing(s)) => {
                update_shape_end(s, world, shift);
            }
            Some(Drag::Moving { last }) => {
                let d = world - *last;
                *last = world;
                for s in self
                    .shapes
                    .iter_mut()
                    .filter(|s| self.selection.contains(&s.id))
                {
                    s.translate(d);
                }
                self.touch();
            }
            Some(Drag::Scaling {
                anchor,
                start_dist,
                original,
            }) => {
                let f = (world.dist(*anchor) / *start_dist).clamp(0.05, 50.0);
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
                self.touch();
            }
            Some(Drag::Rubber { current, .. }) | Some(Drag::EraseArea { current, .. }) => {
                *current = world
            }
            Some(Drag::Erasing { last }) => {
                erase_step = Some((*last, world));
                *last = world;
            }
            _ => {}
        }
        if let Some((a, b)) = erase_step {
            self.erase_along(a, b, r, mode);
        }
    }

    fn on_release(&mut self, button: mouse::Button, pos: Point) {
        let Some(press) = self.press.take() else {
            return;
        };
        let world = self.transform().to_world(pos);
        if let Some(Drag::Pan { .. }) = self.drag {
            self.drag = None;
            if button == mouse::Button::Right && !press.moved {
                self.open_context_menu(world);
            }
            return;
        }
        if button != mouse::Button::Left {
            return;
        }
        if !press.moved && self.tool == Tool::Select {
            self.select_click(world, pos);
        }
        match self.drag.take() {
            Some(Drag::Drawing(mut s)) => {
                s.normalize();
                if !s.is_degenerate() {
                    self.push_undo();
                    self.shapes.push(s);
                }
            }
            Some(Drag::Rubber { start, current }) => {
                let bb = BBox::from_corners(start, current);
                for s in &self.shapes {
                    if s.bbox().intersects(&bb) {
                        self.selection.insert(s.id);
                    }
                }
            }
            Some(Drag::EraseArea { start, current }) => {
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
            _ => {}
        }
    }

    fn select_click(&mut self, world: P, pos: Point) {
        let tol = self.hit_tolerance();
        let shift = self.modifiers.shift();
        let now = Instant::now();
        let double = self.last_click.is_some_and(|(t, p)| {
            now.duration_since(t) < Duration::from_millis(400) && p.distance(pos) < 6.0
        });
        self.last_click = Some((now, pos));
        match self.hit_test(world, tol) {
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
                if double
                    && self
                        .shapes
                        .iter()
                        .any(|s| s.id == id && matches!(s.kind, Kind::Group { .. }))
                {
                    self.selection.clear();
                    self.selection.insert(id);
                    self.ungroup_selection();
                }
            }
            None => {
                if !shift {
                    self.selection.clear();
                }
            }
        }
    }

    fn open_context_menu(&mut self, world: P) {
        let tol = self.hit_tolerance();
        match self.hit_test(world, tol) {
            Some(id) if !self.selection.contains(&id) => {
                self.selection.clear();
                self.selection.insert(id);
            }
            Some(_) => {}
            None => self.selection.clear(),
        }
        if !self.selection.is_empty() {
            self.tool = Tool::Select;
        }
        self.overlay = Some(Overlay::Context(self.pointer_window));
    }

    // ---------------------------------------------------------- keyboard --

    fn key_pressed(&mut self, key: Key, mods: Modifiers) -> Task<Message> {
        self.modifiers = mods;
        let k = key.as_ref();
        if self.dialog.is_some() {
            match k {
                Key::Named(Named::Escape) => self.dialog = None,
                Key::Named(Named::Enter) => return self.dialog_confirm(),
                _ => {}
            }
            return Task::none();
        }
        if self.settings_open {
            if k == Key::Named(Named::Escape) {
                self.settings_open = false;
            }
            return Task::none();
        }
        if self.overlay.is_some() && k == Key::Named(Named::Escape) {
            self.overlay = None;
            return Task::none();
        }
        let cmd = mods.command();
        let shift = mods.shift();
        match k {
            Key::Named(Named::Escape) => {
                if self.drag.is_some() || self.press.is_some() {
                    self.drag = None;
                    self.press = None;
                    self.touch();
                } else {
                    self.selection.clear();
                }
            }
            Key::Named(Named::Delete) | Key::Named(Named::Backspace) => self.delete_selection(),
            Key::Named(Named::Space) => self.space_down = true,
            Key::Character(c) => {
                let c = c.to_lowercase();
                if cmd {
                    match c.as_str() {
                        "z" if shift => self.redo(),
                        "z" => self.undo(),
                        "y" => self.redo(),
                        "a" => self.select_all(),
                        "d" => self.duplicate_selection(),
                        "g" if shift => self.ungroup_selection(),
                        "g" => self.group_selection(),
                        "l" => return self.menu_action(MenuAction::AddToLibrary),
                        "s" => self.save_document(shift),
                        "o" => self.request(Pending::Open),
                        "n" => self.request(Pending::New),
                        "e" if shift => self.export_pdf(),
                        "e" => self.export_png(),
                        "0" => self.reset_view(),
                        "1" => self.zoom_to_fit(),
                        "+" | "=" => self.zoom_by(1.25, self.canvas_center()),
                        "-" => self.zoom_by(0.8, self.canvas_center()),
                        "," => self.settings_open = !self.settings_open,
                        _ => {}
                    }
                } else if !mods.alt() {
                    for tool in Tool::ALL {
                        if tool.hotkey() == c {
                            self.tool = tool;
                        }
                    }
                }
            }
            _ => {}
        }
        Task::none()
    }

    // ----------------------------------------------------------- dialogs --

    fn open_dialog(&mut self, d: Dialog) -> Task<Message> {
        self.dialog = Some(d);
        self.overlay = None;
        iced::widget::operation::focus(iced::widget::Id::new(DIALOG_INPUT_ID))
    }

    fn open_add_to_library(&mut self) -> Task<Message> {
        if self.selection.is_empty() {
            return Task::none();
        }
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
        self.open_dialog(Dialog::AddToLibrary { name, lib })
    }

    fn dialog_confirm(&mut self) -> Task<Message> {
        let Some(dialog) = self.dialog.take() else {
            return Task::none();
        };
        match dialog {
            Dialog::AddToLibrary { name, lib } => self.add_selection_to_library(name, lib),
            Dialog::NewLibrary { name } => {
                if name.trim().is_empty() {
                    self.dialog = Some(Dialog::NewLibrary { name });
                    return Task::none();
                }
                self.current_lib = self.libs.add_library(name.trim());
                self.save_libs();
            }
            Dialog::RenameLibrary { lib, name } => {
                if name.trim().is_empty() {
                    self.dialog = Some(Dialog::RenameLibrary { lib, name });
                    return Task::none();
                }
                if let Some(l) = self.libs.libraries.get_mut(lib) {
                    l.name = name.trim().to_string();
                }
                self.save_libs();
            }
            Dialog::RenameItem { lib, id, name } => {
                if name.trim().is_empty() {
                    self.dialog = Some(Dialog::RenameItem { lib, id, name });
                    return Task::none();
                }
                if let Some(item) = self
                    .libs
                    .libraries
                    .get_mut(lib)
                    .and_then(|l| l.items.iter_mut().find(|i| i.id == id))
                {
                    item.name = name.trim().to_string();
                }
                self.save_libs();
            }
            Dialog::DeleteLibrary { lib } => {
                if self.libs.libraries.len() > 1 && lib < self.libs.libraries.len() {
                    self.libs.libraries.remove(lib);
                    self.current_lib = self.current_lib.min(self.libs.libraries.len() - 1);
                    self.save_libs();
                }
            }
            Dialog::Confirm { pending, .. } => {
                self.dirty = false;
                self.run_pending(pending);
            }
            Dialog::About => {}
        }
        Task::none()
    }

    fn dialog_msg(&mut self, m: DialogMsg) -> Task<Message> {
        match m {
            DialogMsg::Name(n) => {
                if let Some(
                    Dialog::AddToLibrary { name, .. }
                    | Dialog::NewLibrary { name }
                    | Dialog::RenameLibrary { name, .. }
                    | Dialog::RenameItem { name, .. },
                ) = &mut self.dialog
                {
                    *name = n;
                }
            }
            DialogMsg::Lib(i) => {
                if let Some(Dialog::AddToLibrary { lib, .. }) = &mut self.dialog {
                    *lib = i;
                }
            }
            DialogMsg::Confirm => return self.dialog_confirm(),
            DialogMsg::Cancel => self.dialog = None,
        }
        Task::none()
    }

    // ------------------------------------------------------------- menus --

    fn menu_action(&mut self, a: MenuAction) -> Task<Message> {
        self.overlay = None;
        match a {
            MenuAction::New => self.request(Pending::New),
            MenuAction::Open => self.request(Pending::Open),
            MenuAction::Save => self.save_document(false),
            MenuAction::SaveAs => self.save_document(true),
            MenuAction::ExportPng => self.export_png(),
            MenuAction::ExportPdf => self.export_pdf(),
            MenuAction::ImportLibrary => self.import_library(),
            MenuAction::ExportLibrary => self.export_library(),
            MenuAction::Quit => return iced::exit(),
            MenuAction::Undo => self.undo(),
            MenuAction::Redo => self.redo(),
            MenuAction::SelectAll => self.select_all(),
            MenuAction::Duplicate => self.duplicate_selection(),
            MenuAction::Delete => self.delete_selection(),
            MenuAction::Group => self.group_selection(),
            MenuAction::Ungroup => self.ungroup_selection(),
            MenuAction::AddToLibrary => return self.open_add_to_library(),
            MenuAction::Settings => self.settings_open = !self.settings_open,
            MenuAction::ZoomFit => self.zoom_to_fit(),
            MenuAction::ZoomReset => self.reset_view(),
            MenuAction::ZoomIn => self.zoom_by(1.25, self.canvas_center()),
            MenuAction::ZoomOut => self.zoom_by(0.8, self.canvas_center()),
            MenuAction::ToggleGrid => {
                self.settings.show_grid = !self.settings.show_grid;
                self.touch();
            }
            MenuAction::About => return self.open_dialog(Dialog::About),
            MenuAction::BringFront => self.reorder_selection(true),
            MenuAction::SendBack => self.reorder_selection(false),
            MenuAction::NewLibrary => {
                return self.open_dialog(Dialog::NewLibrary {
                    name: String::new(),
                })
            }
            MenuAction::RenameLibrary => {
                let name = self
                    .libs
                    .libraries
                    .get(self.current_lib)
                    .map(|l| l.name.clone())
                    .unwrap_or_default();
                return self.open_dialog(Dialog::RenameLibrary {
                    lib: self.current_lib,
                    name,
                });
            }
            MenuAction::DeleteLibrary => {
                if self.libs.libraries.len() > 1 {
                    return self.open_dialog(Dialog::DeleteLibrary {
                        lib: self.current_lib,
                    });
                }
            }
        }
        Task::none()
    }

    fn lib_msg(&mut self, m: LibMsg) -> Task<Message> {
        match m {
            LibMsg::Select(i) => {
                self.current_lib = i.min(self.libs.libraries.len().saturating_sub(1))
            }
            LibMsg::Search(s) => self.search = s,
            LibMsg::ItemPressed(id) => {
                self.overlay = None;
                self.lib_drag = Some((self.current_lib, id));
                self.lib_drag_start = self.pointer_window;
                self.lib_drag_active = false;
            }
            LibMsg::Insert(id) => {
                self.overlay = None;
                let c = self.visible_center_world();
                self.insert_library_item(self.current_lib, id, c);
            }
            LibMsg::Rename(id) => {
                let lib = self.current_lib;
                let name = self
                    .libs
                    .libraries
                    .get(lib)
                    .and_then(|l| l.items.iter().find(|i| i.id == id))
                    .map(|i| i.name.clone())
                    .unwrap_or_default();
                return self.open_dialog(Dialog::RenameItem { lib, id, name });
            }
            LibMsg::Delete(id) => {
                self.overlay = None;
                if let Some(l) = self.libs.libraries.get_mut(self.current_lib) {
                    l.items.retain(|i| i.id != id);
                }
                self.save_libs();
            }
        }
        Task::none()
    }

    fn settings_msg(&mut self, m: SettingsMsg) {
        let s = &mut self.settings;
        match m {
            SettingsMsg::Cursor(c) => s.cursor = c,
            SettingsMsg::DotSize(v) => s.cursor_dot_size = v,
            SettingsMsg::Grid(g) => {
                s.show_grid = g;
                self.touch();
            }
            SettingsMsg::PngScale(v) => s.png_scale = v,
            SettingsMsg::PenName(i, n) => {
                if let Some(p) = s.highlighters.get_mut(i) {
                    p.name = n;
                }
            }
            SettingsMsg::PenOpacity(i, v) => {
                if let Some(p) = s.highlighters.get_mut(i) {
                    p.opacity = v / 100.0;
                }
            }
            SettingsMsg::PenWidth(i, v) => {
                if let Some(p) = s.highlighters.get_mut(i) {
                    p.width = v;
                }
            }
            SettingsMsg::RemovePen(i) => {
                if s.highlighters.len() > 1 && i < s.highlighters.len() {
                    s.highlighters.remove(i);
                    s.active_highlighter = s.active_highlighter.min(s.highlighters.len() - 1);
                }
            }
            SettingsMsg::AddPen => {
                let pen = s.active_pen();
                s.highlighters.push(HighlighterPen {
                    name: format!("Pen {}", s.highlighters.len() + 1),
                    ..pen
                });
            }
            SettingsMsg::RestorePens => {
                s.highlighters = default_highlighters();
                s.active_highlighter = 0;
            }
            SettingsMsg::EraserMode(m) => s.eraser_mode = m,
            SettingsMsg::EraserRadius(r) => s.eraser_radius = r,
            SettingsMsg::Close => self.settings_open = false,
        }
    }

    fn pick_color(&mut self, c: Color) {
        let Some(Overlay::ColorPicker(target, _)) = self.overlay else {
            return;
        };
        match target {
            ColorTarget::Stroke => {
                self.stroke_color = Color::rgba(c.r, c.g, c.b, 255);
                self.apply_style_to_selection();
            }
            ColorTarget::Fill => {
                self.fill_color = Color::rgba(c.r, c.g, c.b, self.fill_color.a);
                self.apply_style_to_selection();
            }
            ColorTarget::Pen(i) => {
                if let Some(p) = self.settings.highlighters.get_mut(i) {
                    p.color = Color::rgb(c.r, c.g, c.b);
                }
            }
        }
    }

    // ------------------------------------------------------------ update --

    pub fn update(&mut self, msg: Message) -> Task<Message> {
        let task = match msg {
            Message::Canvas(bounds, ev) => {
                self.canvas_event(bounds, ev);
                Task::none()
            }
            Message::KeyPressed(key, mods) => self.key_pressed(key, mods),
            Message::KeyReleased(key) => {
                if key.as_ref() == Key::Named(Named::Space) {
                    self.space_down = false;
                }
                Task::none()
            }
            Message::ModifiersChanged(m) => {
                self.modifiers = m;
                Task::none()
            }
            Message::PointerMoved(p) => {
                self.pointer_window = p;
                if self.lib_drag.is_some()
                    && !self.lib_drag_active
                    && self.lib_drag_start.distance(p) > 6.0
                {
                    self.lib_drag_active = true;
                }
                Task::none()
            }
            Message::PointerReleased => {
                self.style_undo_pushed = false;
                if let Some((lib, id)) = self.lib_drag.take() {
                    if self.lib_drag_active {
                        if self.canvas_rect.contains(self.pointer_window) {
                            let local = Point::new(
                                self.pointer_window.x - self.canvas_rect.x,
                                self.pointer_window.y - self.canvas_rect.y,
                            );
                            let center = self.transform().to_world(local);
                            self.insert_library_item(lib, id, center);
                        }
                    } else {
                        let c = self.visible_center_world();
                        self.insert_library_item(lib, id, c);
                    }
                    self.lib_drag_active = false;
                }
                Task::none()
            }
            Message::SelectTool(t) => {
                self.tool = t;
                if !t.has_dropdown() {
                    self.overlay = None;
                }
                Task::none()
            }
            Message::SetStrokeWidth(w) => {
                self.stroke_width = w;
                self.apply_style_to_selection();
                Task::none()
            }
            Message::SetFillEnabled(f) => {
                self.fill_enabled = f;
                self.apply_style_to_selection();
                Task::none()
            }
            Message::SetFillAlpha(a) => {
                self.fill_color.a = (a.clamp(0.0, 100.0) * 2.55).round() as u8;
                self.apply_style_to_selection();
                Task::none()
            }
            Message::PickColor(c) => {
                self.pick_color(c);
                Task::none()
            }
            Message::OpenOverlay(o) => {
                self.overlay = Some(o);
                Task::none()
            }
            Message::CloseOverlay => {
                self.overlay = None;
                Task::none()
            }
            Message::Menu(a) => self.menu_action(a),
            Message::SelectPen(i) => {
                self.settings.active_highlighter = i;
                self.tool = Tool::Highlighter;
                self.overlay = None;
                Task::none()
            }
            Message::SelectEraser(m) => {
                self.settings.eraser_mode = m;
                self.tool = Tool::Eraser;
                self.overlay = None;
                Task::none()
            }
            Message::Lib(m) => self.lib_msg(m),
            Message::Dialog(m) => self.dialog_msg(m),
            Message::Settings(m) => {
                self.settings_msg(m);
                Task::none()
            }
            Message::Tick => {
                if self
                    .status
                    .as_ref()
                    .is_some_and(|(_, at, _)| at.elapsed() > Duration::from_secs(6))
                {
                    self.status = None;
                }
                Task::none()
            }
            Message::Noop => Task::none(),
        };
        if self.settings != self.saved_settings {
            if let Err(e) = self.settings.save(&self.settings_path) {
                self.set_status(format!("Could not save settings: {e}"), true);
            }
            self.saved_settings = self.settings.clone();
        }
        task
    }
}

impl Default for App {
    fn default() -> Self {
        Self::new()
    }
}

#[derive(serde::Serialize, serde::Deserialize, Default)]
struct Document {
    shapes: Vec<Shape>,
    next_id: u64,
}

/// Global event subscription: keyboard shortcuts (only when no text field
/// consumed the key) and window-wide pointer tracking for drags and popups.
pub fn global_event(
    event: iced::Event,
    status: iced::event::Status,
    _window: iced::window::Id,
) -> Option<Message> {
    match event {
        iced::Event::Keyboard(keyboard::Event::KeyPressed { key, modifiers, .. }) => {
            (status == iced::event::Status::Ignored).then_some(Message::KeyPressed(key, modifiers))
        }
        iced::Event::Keyboard(keyboard::Event::KeyReleased { key, .. }) => {
            Some(Message::KeyReleased(key))
        }
        iced::Event::Keyboard(keyboard::Event::ModifiersChanged(m)) => {
            Some(Message::ModifiersChanged(m))
        }
        iced::Event::Mouse(mouse::Event::CursorMoved { position }) => {
            Some(Message::PointerMoved(position))
        }
        iced::Event::Mouse(mouse::Event::ButtonReleased(mouse::Button::Left)) => {
            Some(Message::PointerReleased)
        }
        _ => None,
    }
}

// ------------------------------------------------------------ free fns ----

/// Update the shape being drawn with the current pointer position.
pub fn update_shape_end(s: &mut Shape, cur: P, constrain: bool) {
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
    }
    out
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::model::Cap;

    fn app() -> (App, PathBuf) {
        let dir = std::env::temp_dir().join(format!(
            "vt-iced-test-{}-{:?}",
            std::process::id(),
            std::thread::current().id()
        ));
        let _ = std::fs::create_dir_all(&dir);
        let mut app = App::with_paths(dir.join("libraries.json"), dir.join("settings.json"));
        app.canvas_rect = Rectangle::new(Point::new(260.0, 76.0), Size::new(1000.0, 700.0));
        (app, dir)
    }

    fn bounds(app: &App) -> Rectangle {
        app.canvas_rect
    }

    fn press(app: &mut App, p: Point) {
        let b = bounds(app);
        let _ = app.update(Message::Canvas(
            b,
            CanvasEvent::Press(mouse::Button::Left, p),
        ));
    }
    fn release(app: &mut App, p: Point) {
        let b = bounds(app);
        let _ = app.update(Message::Canvas(
            b,
            CanvasEvent::Release(mouse::Button::Left, p),
        ));
    }
    fn drag(app: &mut App, from: Point, to: Point) {
        press(app, from);
        let b = bounds(app);
        for i in 1..=8 {
            let t = i as f32 / 8.0;
            let p = Point::new(from.x + (to.x - from.x) * t, from.y + (to.y - from.y) * t);
            let _ = app.update(Message::Canvas(b, CanvasEvent::Move(p)));
        }
        release(app, to);
    }
    fn click(app: &mut App, p: Point) {
        press(app, p);
        release(app, p);
    }
    fn key(app: &mut App, c: &str, mods: Modifiers) {
        let _ = app.update(Message::KeyPressed(Key::Character(c.into()), mods));
    }
    fn named(app: &mut App, n: Named, mods: Modifiers) {
        let _ = app.update(Message::KeyPressed(Key::Named(n), mods));
    }

    #[test]
    fn draw_select_move_group_undo_and_library_roundtrip() {
        let (mut app, dir) = app();
        key(&mut app, "r", Modifiers::empty());
        assert_eq!(app.tool, Tool::Rect);
        let (a, b) = (Point::new(100.0, 100.0), Point::new(300.0, 250.0));
        drag(&mut app, a, b);
        assert_eq!(app.shapes.len(), 1);
        assert!(matches!(app.shapes[0].kind, Kind::Rect { .. }));
        key(&mut app, "a", Modifiers::empty());
        drag(&mut app, Point::new(400.0, 100.0), Point::new(600.0, 100.0));
        key(&mut app, "p", Modifiers::empty());
        drag(&mut app, Point::new(400.0, 300.0), Point::new(600.0, 360.0));
        assert_eq!(app.shapes.len(), 3);
        assert!(app.dirty);

        // Select the rectangle by clicking its left edge, then move it.
        key(&mut app, "v", Modifiers::empty());
        let edge = Point::new(a.x, (a.y + b.y) * 0.5);
        click(&mut app, edge);
        assert_eq!(app.selection.len(), 1);
        let before = app.shapes[0].bbox();
        drag(&mut app, edge, Point::new(edge.x + 50.0, edge.y + 30.0));
        let after = app.shapes[0].bbox();
        assert!(
            (after.min.x - before.min.x - 50.0).abs() < 2.0,
            "{:?} -> {:?}",
            before.min,
            after.min
        );

        // Box-select everything, group, detach, undo/redo.
        drag(&mut app, Point::new(20.0, 20.0), Point::new(900.0, 650.0));
        assert_eq!(app.selection.len(), 3);
        key(&mut app, "g", Modifiers::COMMAND);
        assert_eq!(app.shapes.len(), 1);
        key(&mut app, "g", Modifiers::COMMAND | Modifiers::SHIFT);
        assert_eq!(app.shapes.len(), 3);
        key(&mut app, "z", Modifiers::COMMAND);
        assert_eq!(app.shapes.len(), 1);
        key(&mut app, "z", Modifiers::COMMAND | Modifiers::SHIFT);
        assert_eq!(app.shapes.len(), 3);

        // Library roundtrip through the dialog messages.
        key(&mut app, "a", Modifiers::COMMAND);
        key(&mut app, "l", Modifiers::COMMAND);
        assert!(matches!(app.dialog, Some(Dialog::AddToLibrary { .. })));
        let _ = app.update(Message::Dialog(DialogMsg::Name("Test block".into())));
        let _ = app.update(Message::Dialog(DialogMsg::Confirm));
        assert!(app.dialog.is_none());
        assert_eq!(app.libs.libraries[0].items.len(), 1);
        assert_eq!(app.libs.libraries[0].items[0].name, "Test block");
        assert!(app.libs_path.exists());

        // Click on a thumbnail (press + global release without moving) inserts at the centre.
        let id = app.libs.libraries[0].items[0].id;
        let _ = app.update(Message::Lib(LibMsg::ItemPressed(id)));
        let _ = app.update(Message::PointerReleased);
        assert_eq!(app.shapes.len(), 4);
        assert!(matches!(app.shapes[3].kind, Kind::Group { .. }));
        let gb = app.shapes[3].bbox();
        assert!(gb.center().dist(app.visible_center_world()) < 1.0);

        // Drag a thumbnail onto the canvas: dropped under the pointer.
        let _ = app.update(Message::Lib(LibMsg::ItemPressed(id)));
        let _ = app.update(Message::PointerMoved(Point::new(500.0, 400.0)));
        let _ = app.update(Message::PointerMoved(Point::new(700.0, 500.0)));
        assert!(app.lib_drag_active);
        let _ = app.update(Message::PointerReleased);
        assert_eq!(app.shapes.len(), 5);
        let local = Point::new(700.0 - app.canvas_rect.x, 500.0 - app.canvas_rect.y);
        assert!(
            app.shapes[4]
                .bbox()
                .center()
                .dist(app.transform().to_world(local))
                < 1.0
        );

        named(&mut app, Named::Delete, Modifiers::empty());
        assert_eq!(app.shapes.len(), 4);
        let _ = std::fs::remove_dir_all(dir);
    }

    #[test]
    fn shift_constrains_and_resizes() {
        let (mut app, dir) = app();
        key(&mut app, "l", Modifiers::empty());
        let _ = app.update(Message::ModifiersChanged(Modifiers::SHIFT));
        drag(&mut app, Point::new(100.0, 100.0), Point::new(200.0, 120.0));
        let Kind::Line { a, b } = &app.shapes[0].kind else {
            panic!("expected line")
        };
        assert!((a.y - b.y).abs() < 1e-3, "snapped to horizontal");
        let _ = app.update(Message::ModifiersChanged(Modifiers::empty()));

        key(&mut app, "r", Modifiers::empty());
        drag(&mut app, Point::new(300.0, 300.0), Point::new(500.0, 400.0));
        key(&mut app, "v", Modifiers::empty());
        click(&mut app, Point::new(300.0, 350.0)); // left edge of the rectangle
        assert_eq!(app.selection.len(), 1);
        let before = app.shapes[1].bbox();
        // Shift+drag the right edge of the rectangle: bottom-left corner stays.
        let _ = app.update(Message::ModifiersChanged(Modifiers::SHIFT));
        let t = app.transform();
        let grab = Point::new(500.0, 340.0); // right edge, nearer the top-right corner
        let anchor_world = P::new(before.min.x, before.max.y);
        let anchor = t.to_screen(anchor_world);
        let to = Point::new(
            anchor.x + (grab.x - anchor.x) * 1.5,
            anchor.y + (grab.y - anchor.y) * 1.5,
        );
        drag(&mut app, grab, to);
        let after = app.shapes[1].bbox();
        assert!(
            P::new(after.min.x, after.max.y).dist(anchor_world) < 1.0,
            "{anchor_world:?} vs {after:?}"
        );
        assert!((after.width() / before.width() - 1.5).abs() < 0.1);
        let _ = std::fs::remove_dir_all(dir);
    }

    #[test]
    fn highlighter_and_eraser_modes() {
        let (mut app, dir) = app();
        key(&mut app, "h", Modifiers::empty());
        app.settings.active_highlighter = 1;
        drag(&mut app, Point::new(100.0, 200.0), Point::new(400.0, 200.0));
        let s = &app.shapes[0];
        assert!(matches!(s.kind, Kind::Highlight { .. }));
        assert_eq!(s.style.cap, Cap::Butt);
        assert_eq!(s.style.color.a, 102);

        key(&mut app, "p", Modifiers::empty());
        let (a, b) = (Point::new(100.0, 300.0), Point::new(500.0, 300.0));
        drag(&mut app, a, b);
        key(&mut app, "r", Modifiers::empty());
        drag(&mut app, Point::new(100.0, 400.0), Point::new(300.0, 500.0));
        assert_eq!(app.shapes.len(), 3);

        key(&mut app, "e", Modifiers::empty());
        app.settings.eraser_mode = EraserMode::Stroke;
        app.settings.eraser_radius = 6.0;
        let mid = Point::new(300.0, 300.0);
        drag(
            &mut app,
            Point::new(mid.x, mid.y - 30.0),
            Point::new(mid.x, mid.y + 30.0),
        );
        let pens = app
            .shapes
            .iter()
            .filter(|s| matches!(s.kind, Kind::Freehand { .. }))
            .count();
        assert_eq!(pens, 2, "stroke split in two");
        let undo_len = app.undo.len();
        drag(&mut app, Point::new(800.0, 600.0), Point::new(850.0, 650.0));
        assert_eq!(
            app.undo.len(),
            undo_len,
            "erasing nothing costs no undo step"
        );
        key(&mut app, "z", Modifiers::COMMAND);
        assert_eq!(app.shapes.len(), 3);

        app.settings.eraser_mode = EraserMode::Shape;
        click(&mut app, Point::new(100.0, 450.0));
        assert_eq!(app.shapes.len(), 2, "rectangle removed whole");

        app.settings.eraser_mode = EraserMode::Area;
        drag(&mut app, Point::new(50.0, 150.0), Point::new(600.0, 350.0));
        assert!(app.shapes.is_empty());
        let _ = std::fs::remove_dir_all(dir);
    }

    #[test]
    fn right_click_opens_context_menu_and_settings_persist() {
        let (mut app, dir) = app();
        key(&mut app, "r", Modifiers::empty());
        drag(&mut app, Point::new(100.0, 100.0), Point::new(300.0, 200.0));
        let b = bounds(&app);
        let _ = app.update(Message::PointerMoved(Point::new(400.0, 300.0)));
        let _ = app.update(Message::Canvas(
            b,
            CanvasEvent::Press(mouse::Button::Right, Point::new(100.0, 150.0)),
        ));
        let _ = app.update(Message::Canvas(
            b,
            CanvasEvent::Release(mouse::Button::Right, Point::new(100.0, 150.0)),
        ));
        assert!(matches!(app.overlay, Some(Overlay::Context(_))));
        assert_eq!(app.selection.len(), 1);
        assert_eq!(app.tool, Tool::Select);
        let _ = app.update(Message::Menu(MenuAction::Duplicate));
        assert_eq!(app.shapes.len(), 2);
        assert!(app.overlay.is_none());

        let _ = app.update(Message::Settings(SettingsMsg::Grid(false)));
        let _ = app.update(Message::Settings(SettingsMsg::Cursor(CursorMode::Hidden)));
        let reloaded = Settings::load(&app.settings_path);
        assert!(!reloaded.show_grid);
        assert_eq!(reloaded.cursor, CursorMode::Hidden);
        let _ = std::fs::remove_dir_all(dir);
    }
}
