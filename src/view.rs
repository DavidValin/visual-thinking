//! The view: menus, tool strip, library panel, canvas, status bar, dialogs
//! and popups.

use crate::app::{
    App, ColorTarget, Dialog, DialogMsg, LibMsg, MenuAction, MenuId, Message, Overlay, SettingsMsg,
    Tool, DIALOG_INPUT_ID, LIBRARY_PANEL_WIDTH, MENU_BAR_HEIGHT, TOOL_BUTTON_STEP,
    TOOL_STRIP_HEIGHT,
};
use crate::canvas_view::{CanvasView, IconView, ThumbView};
use crate::model::Color;
use crate::settings::{CursorMode, EraserMode};
use iced::widget::{
    button, canvas, center, checkbox, column, container, mouse_area, opaque, pick_list, pin, radio,
    row, scrollable, slider, space, stack, text, text_input, tooltip, Column, Row,
};
use iced::{Border, Center, Element, Fill, Length, Point, Theme};

type E<'a> = Element<'a, Message>;

const PALETTE: [Color; 24] = [
    Color::rgb(30, 30, 30),
    Color::rgb(90, 90, 90),
    Color::rgb(150, 150, 150),
    Color::rgb(210, 210, 210),
    Color::rgb(255, 255, 255),
    Color::rgb(220, 38, 38),
    Color::rgb(234, 88, 12),
    Color::rgb(245, 158, 11),
    Color::rgb(234, 179, 8),
    Color::rgb(132, 204, 22),
    Color::rgb(34, 197, 94),
    Color::rgb(20, 184, 166),
    Color::rgb(6, 182, 212),
    Color::rgb(59, 130, 246),
    Color::rgb(79, 70, 229),
    Color::rgb(168, 85, 247),
    Color::rgb(236, 72, 153),
    Color::rgb(120, 53, 15),
    Color::rgb(254, 243, 199),
    Color::rgb(220, 252, 231),
    Color::rgb(219, 234, 254),
    Color::rgb(252, 231, 243),
    Color::rgb(237, 233, 254),
    Color::rgb(255, 225, 0),
];

fn gray(v: u8) -> iced::Color {
    iced::Color::from_rgb8(v, v, v)
}

fn panel_style(_theme: &Theme) -> container::Style {
    container::Style {
        background: Some(gray(245).into()),
        ..Default::default()
    }
}

fn separator<'a>() -> E<'a> {
    container(space().width(1).height(24))
        .style(|_| container::Style {
            background: Some(gray(205).into()),
            ..Default::default()
        })
        .into()
}

pub fn view(app: &App) -> E<'_> {
    let main = column![
        menu_bar(app),
        row![
            library_panel(app),
            column![tool_strip(app), canvas_area(app)]
                .width(Fill)
                .height(Fill)
        ]
        .height(Fill),
        status_bar(app),
    ]
    .width(Fill)
    .height(Fill);

    let mut layers: Vec<E> = vec![main.into()];
    if let Some(d) = &app.dialog {
        layers.push(modal(
            dialog_view(app, d),
            Message::Dialog(DialogMsg::Cancel),
        ));
    }
    if app.settings_open {
        layers.push(modal(
            settings_view(app),
            Message::Settings(SettingsMsg::Close),
        ));
    }
    if let Some(o) = &app.overlay {
        layers.push(opaque(
            mouse_area(container(space()).width(Fill).height(Fill))
                .on_press(Message::CloseOverlay)
                .on_right_press(Message::CloseOverlay),
        ));
        layers.push(overlay_view(app, o));
    }
    stack(layers).width(Fill).height(Fill).into()
}

fn modal<'a>(content: E<'a>, on_backdrop: Message) -> E<'a> {
    opaque(
        mouse_area(center(opaque(content)).style(|_| {
            container::Style {
                background: Some(
                    iced::Color {
                        a: 0.35,
                        ..iced::Color::BLACK
                    }
                    .into(),
                ),
                ..Default::default()
            }
        }))
        .on_press(on_backdrop),
    )
}

fn card<'a>(title: &'a str, body: impl Into<E<'a>>, width: f32) -> E<'a> {
    container(column![text(title).size(17), body.into()].spacing(12))
        .padding(18)
        .width(width)
        .style(|_| container::Style {
            background: Some(iced::Color::WHITE.into()),
            border: Border {
                color: gray(200),
                width: 1.0,
                radius: 10.0.into(),
            },
            ..Default::default()
        })
        .into()
}

// -------------------------------------------------------------- menu bar --

const MENUS: [(MenuId, &str); 4] = [
    (MenuId::File, "File"),
    (MenuId::Edit, "Edit"),
    (MenuId::View, "View"),
    (MenuId::Help, "Help"),
];
/// Approximate rendered widths of the menu buttons (label + padding), used
/// only to place each dropdown under its button.
const MENU_WIDTHS: [f32; 4] = [44.0, 44.0, 51.0, 49.0];
const MENU_SPACING: f32 = 2.0;

fn menu_x(idx: usize) -> f32 {
    6.0 + MENU_WIDTHS
        .iter()
        .take(idx)
        .map(|w| w + MENU_SPACING)
        .sum::<f32>()
}

fn menu_bar(app: &App) -> E<'_> {
    let mut r = Row::new()
        .spacing(MENU_SPACING)
        .align_y(Center)
        .padding([0, 6]);
    let menu_open = matches!(app.overlay, Some(Overlay::Menu(_)));
    for (id, label) in MENUS {
        let open = app.overlay == Some(Overlay::Menu(id));
        let b = button(text(label).size(14))
            .padding([4, 10])
            .style(if open { button::primary } else { button::text })
            .on_press(Message::OpenOverlay(Overlay::Menu(id)));
        let b = mouse_area(b).on_enter(if menu_open {
            Message::OpenOverlay(Overlay::Menu(id))
        } else {
            Message::Noop
        });
        r = r.push(b);
    }
    container(r)
        .width(Fill)
        .height(MENU_BAR_HEIGHT)
        .style(panel_style)
        .into()
}

enum Entry {
    Item {
        label: &'static str,
        shortcut: &'static str,
        action: MenuAction,
        enabled: bool,
    },
    Sep,
}

fn item(label: &'static str, shortcut: &'static str, action: MenuAction) -> Entry {
    Entry::Item {
        label,
        shortcut,
        action,
        enabled: true,
    }
}

fn item_if(
    enabled: bool,
    label: &'static str,
    shortcut: &'static str,
    action: MenuAction,
) -> Entry {
    Entry::Item {
        label,
        shortcut,
        action,
        enabled,
    }
}

fn menu_entries(app: &App, id: MenuId) -> Vec<Entry> {
    let has_sel = !app.selection.is_empty();
    match id {
        MenuId::File => vec![
            item("New canvas", "Ctrl+N", MenuAction::New),
            item("Open…", "Ctrl+O", MenuAction::Open),
            item("Save", "Ctrl+S", MenuAction::Save),
            item("Save as…", "Ctrl+Shift+S", MenuAction::SaveAs),
            Entry::Sep,
            item("Export PNG…", "Ctrl+E", MenuAction::ExportPng),
            item("Export PDF…", "Ctrl+Shift+E", MenuAction::ExportPdf),
            Entry::Sep,
            item("Import library…", "", MenuAction::ImportLibrary),
            item("Export current library…", "", MenuAction::ExportLibrary),
            Entry::Sep,
            item("Quit", "", MenuAction::Quit),
        ],
        MenuId::Edit => vec![
            item_if(!app.undo.is_empty(), "Undo", "Ctrl+Z", MenuAction::Undo),
            item_if(
                !app.redo.is_empty(),
                "Redo",
                "Ctrl+Shift+Z",
                MenuAction::Redo,
            ),
            Entry::Sep,
            item("Select all", "Ctrl+A", MenuAction::SelectAll),
            item_if(has_sel, "Duplicate", "Ctrl+D", MenuAction::Duplicate),
            item_if(has_sel, "Delete", "Del", MenuAction::Delete),
            Entry::Sep,
            item_if(
                app.selection.len() >= 2,
                "Group",
                "Ctrl+G",
                MenuAction::Group,
            ),
            item_if(
                app.selection_has_group(),
                "Detach shapes",
                "Ctrl+Shift+G",
                MenuAction::Ungroup,
            ),
            Entry::Sep,
            item_if(
                has_sel,
                "Add selection to library…",
                "Ctrl+L",
                MenuAction::AddToLibrary,
            ),
            Entry::Sep,
            item("Settings…", "Ctrl+,", MenuAction::Settings),
        ],
        MenuId::View => vec![
            item("Zoom to fit", "Ctrl+1", MenuAction::ZoomFit),
            item("Reset zoom", "Ctrl+0", MenuAction::ZoomReset),
            item("Zoom in", "Ctrl++", MenuAction::ZoomIn),
            item("Zoom out", "Ctrl+-", MenuAction::ZoomOut),
            Entry::Sep,
            item(
                if app.settings.show_grid {
                    "Hide grid"
                } else {
                    "Show grid"
                },
                "",
                MenuAction::ToggleGrid,
            ),
        ],
        MenuId::Help => vec![item("About Visual Thinking…", "", MenuAction::About)],
        MenuId::Library => vec![
            item("New library…", "", MenuAction::NewLibrary),
            item("Rename library…", "", MenuAction::RenameLibrary),
            item_if(
                app.libs.libraries.len() > 1,
                "Delete library…",
                "",
                MenuAction::DeleteLibrary,
            ),
            Entry::Sep,
            item("Import library…", "", MenuAction::ImportLibrary),
            item("Export library…", "", MenuAction::ExportLibrary),
        ],
    }
}

fn menu_button<'a>(
    label: impl text::IntoFragment<'a>,
    shortcut: &'a str,
    msg: Option<Message>,
) -> E<'a> {
    let content = row![
        text(label).size(13),
        space::horizontal(),
        text(shortcut).size(11).color(gray(130))
    ]
    .spacing(24)
    .align_y(Center);
    button(content)
        .width(Fill)
        .padding([5, 10])
        .style(button::text)
        .on_press_maybe(msg)
        .into()
}

/// Drop shadow for popups. None under the software renderer, where iced
/// 0.14's tiny-skia backend re-paints the unclipped shadow on every partial
/// redraw and turns the popup black (see `crate::software_renderer`).
fn popup_shadow() -> iced::Shadow {
    if crate::software_renderer() {
        return iced::Shadow::default();
    }
    iced::Shadow {
        color: iced::Color {
            a: 0.18,
            ..iced::Color::BLACK
        },
        offset: iced::Vector::new(0.0, 3.0),
        blur_radius: 8.0,
    }
}

fn popup<'a>(content: impl Into<E<'a>>, x: f32, y: f32, width: f32) -> E<'a> {
    let boxed = container(content)
        .padding(4)
        .width(width)
        .style(|_| container::Style {
            background: Some(iced::Color::WHITE.into()),
            border: Border {
                color: gray(190),
                width: 1.0,
                radius: 6.0.into(),
            },
            shadow: popup_shadow(),
            ..Default::default()
        });
    pin(boxed).x(x.max(0.0)).y(y.max(0.0)).into()
}

fn entries_column<'a>(entries: Vec<Entry>) -> Column<'a, Message> {
    let mut col = Column::new().spacing(1);
    for e in entries {
        col = col.push(match e {
            Entry::Sep => container(space().width(Fill).height(1))
                .style(|_| container::Style {
                    background: Some(gray(225).into()),
                    ..Default::default()
                })
                .into(),
            Entry::Item {
                label,
                shortcut,
                action,
                enabled,
            } => menu_button(label, shortcut, enabled.then_some(Message::Menu(action))),
        });
    }
    col
}

fn overlay_view<'a>(app: &'a App, o: &Overlay) -> E<'a> {
    match o {
        Overlay::Menu(MenuId::Library) => {
            let mut col = entries_column(menu_entries(app, MenuId::Library));
            col = col.push(
                container(
                    text(format!("Stored in {}", app.libs_path.display()))
                        .size(10)
                        .color(gray(130)),
                )
                .padding([4, 10]),
            );
            popup(
                col,
                LIBRARY_PANEL_WIDTH - 250.0,
                MENU_BAR_HEIGHT + 34.0,
                240.0,
            )
        }
        Overlay::Menu(id) => {
            let idx = MENUS.iter().position(|(m, _)| m == id).unwrap_or(0);
            popup(
                entries_column(menu_entries(app, *id)),
                menu_x(idx),
                MENU_BAR_HEIGHT,
                250.0,
            )
        }
        Overlay::Context(p) => {
            let has_sel = !app.selection.is_empty();
            let entries = vec![
                item_if(
                    app.selection_has_group(),
                    "Detach shapes",
                    "Ctrl+Shift+G",
                    MenuAction::Ungroup,
                ),
                item_if(
                    app.selection.len() >= 2,
                    "Group",
                    "Ctrl+G",
                    MenuAction::Group,
                ),
                Entry::Sep,
                item_if(
                    has_sel,
                    "Add to library…",
                    "Ctrl+L",
                    MenuAction::AddToLibrary,
                ),
                item_if(has_sel, "Duplicate", "Ctrl+D", MenuAction::Duplicate),
                item_if(has_sel, "Bring to front", "", MenuAction::BringFront),
                item_if(has_sel, "Send to back", "", MenuAction::SendBack),
                Entry::Sep,
                item_if(has_sel, "Delete", "Del", MenuAction::Delete),
                item("Select all", "Ctrl+A", MenuAction::SelectAll),
            ];
            popup(entries_column(entries), p.x, p.y, 230.0)
        }
        Overlay::ItemMenu(id, p) => {
            let id = *id;
            let col = column![
                menu_button(
                    "Insert into canvas",
                    "",
                    Some(Message::Lib(LibMsg::Insert(id)))
                ),
                menu_button("Rename…", "", Some(Message::Lib(LibMsg::Rename(id)))),
                menu_button("Delete", "", Some(Message::Lib(LibMsg::Delete(id)))),
            ]
            .spacing(1);
            popup(col, p.x, p.y, 200.0)
        }
        Overlay::ToolDropdown(tool) => {
            let x = LIBRARY_PANEL_WIDTH
                + 8.0
                + tool.index() as f32 * TOOL_BUTTON_STEP
                + if tool.index() > 0 { 13.0 } else { 0.0 };
            let y = MENU_BAR_HEIGHT + TOOL_STRIP_HEIGHT - 2.0;
            let mut col = Column::new().spacing(2);
            match tool {
                Tool::Highlighter => {
                    col = col.push(
                        container(text("Highlighter pens").size(11).color(gray(130)))
                            .padding([4, 10]),
                    );
                    for (i, pen) in app.settings.highlighters.iter().enumerate() {
                        let st = pen.style();
                        let swatch =
                            container(space().width(44).height((pen.width * 0.5).clamp(4.0, 16.0)))
                                .style(move |_| container::Style {
                                    background: Some(st.color.to_iced().into()),
                                    ..Default::default()
                                });
                        let active = i == app.settings.active_highlighter;
                        col = col.push(
                            button(
                                row![swatch, text(&pen.name).size(13)]
                                    .spacing(10)
                                    .align_y(Center),
                            )
                            .width(Fill)
                            .padding([5, 10])
                            .style(if active {
                                button::primary
                            } else {
                                button::text
                            })
                            .on_press(Message::SelectPen(i)),
                        );
                    }
                }
                Tool::Eraser => {
                    col = col.push(
                        container(text("Eraser types").size(11).color(gray(130))).padding([4, 10]),
                    );
                    for mode in EraserMode::ALL {
                        let active = mode == app.settings.eraser_mode;
                        col = col.push(
                            button(
                                column![
                                    text(mode.label()).size(13),
                                    text(mode.description()).size(10).color(if active {
                                        gray(235)
                                    } else {
                                        gray(120)
                                    })
                                ]
                                .spacing(1),
                            )
                            .width(Fill)
                            .padding([5, 10])
                            .style(if active {
                                button::primary
                            } else {
                                button::text
                            })
                            .on_press(Message::SelectEraser(mode)),
                        );
                    }
                }
                _ => {}
            }
            col = col.push(
                container(space().width(Fill).height(1)).style(|_| container::Style {
                    background: Some(gray(225).into()),
                    ..Default::default()
                }),
            );
            col = col.push(menu_button(
                "Settings…",
                "Ctrl+,",
                Some(Message::Menu(MenuAction::Settings)),
            ));
            popup(col, x, y, 250.0)
        }
        Overlay::ColorPicker(target, p) => {
            let mut rows = Column::new().spacing(4);
            for chunk in PALETTE.chunks(6) {
                let mut r = Row::new().spacing(4);
                for c in chunk {
                    let c = *c;
                    r = r.push(
                        button(space().width(22).height(22))
                            .padding(0)
                            .style(move |_, status| button::Style {
                                background: Some(c.to_iced().into()),
                                border: Border {
                                    color: if matches!(status, button::Status::Hovered) {
                                        gray(40)
                                    } else {
                                        gray(190)
                                    },
                                    width: 1.0,
                                    radius: 4.0.into(),
                                },
                                ..Default::default()
                            })
                            .on_press(Message::PickColor(c)),
                    );
                }
                rows = rows.push(r);
            }
            if *target == ColorTarget::Fill {
                let pct = app.fill_color.a as f32 / 2.55;
                rows = rows.push(
                    row![
                        text("Opacity").size(12),
                        slider(5.0..=100.0, pct, Message::SetFillAlpha).width(100),
                        text(format!("{pct:.0}%")).size(12)
                    ]
                    .spacing(8)
                    .align_y(Center),
                );
            }
            popup(container(rows).padding(6), p.x - 10.0, p.y + 10.0, 180.0)
        }
    }
}

// ------------------------------------------------------------ tool strip --

fn tool_button(app: &App, tool: Tool) -> E<'_> {
    let active = app.tool == tool;
    let fg = if active { iced::Color::WHITE } else { gray(45) };
    let accent = if tool == Tool::Highlighter {
        app.settings.active_pen().color.to_iced()
    } else {
        iced::Color::TRANSPARENT
    };
    let icon = canvas(IconView {
        tool,
        color: fg,
        accent,
    })
    .width(20)
    .height(20);
    let b = button(icon)
        .padding(6)
        .style(if active {
            button::primary
        } else {
            button::text
        })
        .on_press(Message::SelectTool(tool));
    let b: E = if tool.has_dropdown() {
        mouse_area(b)
            .on_enter(Message::OpenOverlay(Overlay::ToolDropdown(tool)))
            .into()
    } else {
        b.into()
    };
    let tip = format!("{} ({})", tool.name(), tool.hotkey().to_uppercase());
    tooltip(
        b,
        container(text(tip).size(12))
            .padding(6)
            .style(container::rounded_box),
        tooltip::Position::Bottom,
    )
    .into()
}

fn color_button(color: Color, target: ColorTarget, tip: &'static str, anchor: Point) -> E<'static> {
    let b = button(space().width(26).height(18))
        .padding(0)
        .style(move |_, _| button::Style {
            background: Some(color.to_iced().into()),
            border: Border {
                color: gray(120),
                width: 1.0,
                radius: 4.0.into(),
            },
            ..Default::default()
        })
        .on_press(Message::OpenOverlay(Overlay::ColorPicker(target, anchor)));
    tooltip(
        b,
        container(text(tip).size(12))
            .padding(6)
            .style(container::rounded_box),
        tooltip::Position::Bottom,
    )
    .into()
}

fn tool_strip(app: &App) -> E<'_> {
    let mut r = Row::new().spacing(4).align_y(Center).padding([5, 8]);
    for tool in Tool::ALL {
        r = r.push(tool_button(app, tool));
        if tool == Tool::Select {
            r = r.push(separator());
        }
    }
    r = r.push(separator());
    let anchor = app.pointer_window;
    r = r.push(color_button(
        app.stroke_color,
        ColorTarget::Stroke,
        "Stroke colour",
        anchor,
    ));
    r = r.push(
        slider(0.5..=30.0, app.stroke_width, Message::SetStrokeWidth)
            .step(0.5_f32)
            .width(90),
    );
    r = r.push(text(format!("{:.1} px", app.stroke_width)).size(12));
    r = r.push(
        checkbox(app.fill_enabled)
            .label("Fill")
            .on_toggle(Message::SetFillEnabled)
            .size(16)
            .text_size(13),
    );
    if app.fill_enabled {
        r = r.push(color_button(
            app.fill_color,
            ColorTarget::Fill,
            "Fill colour",
            anchor,
        ));
    }
    r = r.push(separator());
    let has_sel = !app.selection.is_empty();
    r = r.push(
        button(text("Add to library").size(13))
            .padding([4, 8])
            .style(button::secondary)
            .on_press_maybe(has_sel.then_some(Message::Menu(MenuAction::AddToLibrary))),
    );
    r = r.push(
        button(text("Delete").size(13))
            .padding([4, 8])
            .style(button::secondary)
            .on_press_maybe(has_sel.then_some(Message::Menu(MenuAction::Delete))),
    );
    r = r.push(
        button(text("Settings").size(13))
            .padding([4, 8])
            .style(if app.settings_open {
                button::primary
            } else {
                button::secondary
            })
            .on_press(Message::Menu(MenuAction::Settings)),
    );
    r = r.push(space::horizontal());
    r = r.push(
        button(text("Export PNG").size(13))
            .padding([4, 8])
            .style(button::secondary)
            .on_press(Message::Menu(MenuAction::ExportPng)),
    );
    r = r.push(
        button(text("Export PDF").size(13))
            .padding([4, 8])
            .style(button::secondary)
            .on_press(Message::Menu(MenuAction::ExportPdf)),
    );
    container(r)
        .width(Fill)
        .height(TOOL_STRIP_HEIGHT)
        .style(panel_style)
        .into()
}

fn canvas_area(app: &App) -> E<'_> {
    canvas(CanvasView { app }).width(Fill).height(Fill).into()
}

// ---------------------------------------------------------- library panel --

#[derive(Clone, PartialEq, Eq)]
struct LibChoice {
    idx: usize,
    name: String,
}

impl std::fmt::Display for LibChoice {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.write_str(&self.name)
    }
}

fn library_panel(app: &App) -> E<'_> {
    let choices: Vec<LibChoice> = app
        .libs
        .libraries
        .iter()
        .enumerate()
        .map(|(idx, l)| LibChoice {
            idx,
            name: format!("{} ({})", l.name, l.items.len()),
        })
        .collect();
    let selected = choices.get(app.current_lib).cloned();
    let header = row![
        text("Library").size(18),
        space::horizontal(),
        tooltip(
            button(text("+").size(14))
                .padding([2, 9])
                .style(button::secondary)
                .on_press(Message::Menu(MenuAction::NewLibrary)),
            container(text("New library").size(12))
                .padding(6)
                .style(container::rounded_box),
            tooltip::Position::Bottom
        ),
        button(text("…").size(14))
            .padding([2, 9])
            .style(button::secondary)
            .on_press(Message::OpenOverlay(Overlay::Menu(MenuId::Library))),
    ]
    .spacing(4)
    .align_y(Center);

    let picker = pick_list(choices, selected, |c: LibChoice| {
        Message::Lib(LibMsg::Select(c.idx))
    })
    .width(Fill)
    .text_size(13);
    let search = text_input("Search images…", &app.search)
        .on_input(|s| Message::Lib(LibMsg::Search(s)))
        .size(13)
        .padding(6);

    let body: E = match app.libs.libraries.get(app.current_lib) {
        Some(lib) if lib.items.is_empty() => text("This library is empty.\n\nDraw something, select it and press \"Add to library\" (Ctrl+L) to store it here.").size(12).color(gray(120)).into(),
        Some(lib) => {
            let matching: Vec<_> = lib.items.iter().filter(|i| i.matches(&app.search)).collect();
            if matching.is_empty() {
                text("No images match your search.").size(12).color(gray(120)).into()
            } else {
                let mut col = Column::new().spacing(8);
                for pair in matching.chunks(2) {
                    let mut r = Row::new().spacing(8);
                    for item in pair {
                        let thumb = container(canvas(ThumbView { shapes: &item.shapes, width: item.width, height: item.height }).width(96).height(96)).style(|_| container::Style {
                            background: Some(iced::Color::WHITE.into()),
                            border: Border { color: gray(200), width: 1.0, radius: 6.0.into() },
                            ..Default::default()
                        });
                        let area = mouse_area(thumb)
                            .on_press(Message::Lib(LibMsg::ItemPressed(item.id)))
                            .on_right_press(Message::OpenOverlay(Overlay::ItemMenu(item.id, app.pointer_window)))
                            .interaction(iced::mouse::Interaction::Pointer);
                        let tip = container(text(format!("{}\nClick to insert, or drag onto the canvas.\nRight-click for options.", item.name)).size(12)).padding(6).style(container::rounded_box);
                        r = r.push(column![tooltip(area, tip, tooltip::Position::Bottom), text(&item.name).size(11)].spacing(3).align_x(Center).width(110));
                    }
                    col = col.push(r);
                }
                col.into()
            }
        }
        None => space().into(),
    };

    container(
        column![
            header,
            picker,
            search,
            scrollable(container(body).padding([4, 0])).height(Fill)
        ]
        .spacing(6)
        .padding(8),
    )
    .width(LIBRARY_PANEL_WIDTH)
    .height(Fill)
    .style(panel_style)
    .into()
}

// ------------------------------------------------------------ status bar --

fn status_bar(app: &App) -> E<'_> {
    let left: E = match &app.status {
        Some((msg, _, true)) => text(msg)
            .size(12)
            .color(iced::Color::from_rgb8(190, 40, 40))
            .into(),
        Some((msg, _, false)) => text(msg).size(12).into(),
        None => {
            let hint = match app.tool {
                Tool::Eraser => format!("{}: {}. Hover the eraser button to change type.", app.settings.eraser_mode.label(), app.settings.eraser_mode.description()),
                Tool::Highlighter => format!("Highlighter \"{}\": drag to highlight. Hover the button for other pens; edit them in Settings.", app.settings.active_pen().name),
                t => t.hint().to_string(),
            };
            text(hint).size(12).color(gray(110)).into()
        }
    };
    let n = app.shapes.len();
    let sel = app.selection.len();
    let count = if sel > 0 {
        format!("{sel} of {n} selected")
    } else {
        format!("{n} shape{}", if n == 1 { "" } else { "s" })
    };
    let r = row![
        left,
        space::horizontal(),
        text(count).size(12).color(gray(110)),
        text(format!("{:.0}%", app.zoom * 100.0))
            .size(12)
            .color(gray(110))
    ]
    .spacing(16)
    .align_y(Center)
    .padding([0, 8]);
    container(r)
        .width(Fill)
        .height(24)
        .style(panel_style)
        .into()
}

// --------------------------------------------------------------- dialogs --

fn dialog_input<'a>(value: &str) -> E<'a> {
    text_input("", value)
        .id(iced::widget::Id::new(DIALOG_INPUT_ID))
        .on_input(|s| Message::Dialog(DialogMsg::Name(s)))
        .on_submit(Message::Dialog(DialogMsg::Confirm))
        .padding(6)
        .size(14)
        .into()
}

fn dialog_buttons<'a>(ok: &'static str, enabled: bool) -> E<'a> {
    row![
        button(text(ok).size(13))
            .padding([5, 12])
            .style(button::primary)
            .on_press_maybe(enabled.then_some(Message::Dialog(DialogMsg::Confirm))),
        button(text("Cancel").size(13))
            .padding([5, 12])
            .style(button::secondary)
            .on_press(Message::Dialog(DialogMsg::Cancel)),
    ]
    .spacing(8)
    .into()
}

fn dialog_view<'a>(app: &'a App, d: &'a Dialog) -> E<'a> {
    match d {
        Dialog::AddToLibrary { name, lib } => {
            let n = app.selection.len();
            let choices: Vec<LibChoice> = app
                .libs
                .libraries
                .iter()
                .enumerate()
                .map(|(idx, l)| LibChoice {
                    idx,
                    name: l.name.clone(),
                })
                .collect();
            let selected = choices.get(*lib).cloned();
            card(
                "Add selection to library",
                column![
                    text(format!(
                        "Turn the {} selected shape{} into a reusable image.",
                        n,
                        if n == 1 { "" } else { "s" }
                    ))
                    .size(13),
                    text("Name").size(12).color(gray(110)),
                    dialog_input(name),
                    text("Library").size(12).color(gray(110)),
                    pick_list(choices, selected, |c: LibChoice| Message::Dialog(
                        DialogMsg::Lib(c.idx)
                    ))
                    .width(Fill)
                    .text_size(13),
                    dialog_buttons("Add", true),
                ]
                .spacing(8),
                380.0,
            )
        }
        Dialog::NewLibrary { name } => card(
            "New library",
            column![
                text("Library name").size(12).color(gray(110)),
                dialog_input(name),
                dialog_buttons("Create", !name.trim().is_empty())
            ]
            .spacing(8),
            340.0,
        ),
        Dialog::RenameLibrary { name, .. } => card(
            "Rename library",
            column![
                text("New name").size(12).color(gray(110)),
                dialog_input(name),
                dialog_buttons("Rename", !name.trim().is_empty())
            ]
            .spacing(8),
            340.0,
        ),
        Dialog::RenameItem { name, .. } => card(
            "Rename image",
            column![
                text("New name").size(12).color(gray(110)),
                dialog_input(name),
                dialog_buttons("Rename", !name.trim().is_empty())
            ]
            .spacing(8),
            340.0,
        ),
        Dialog::DeleteLibrary { lib } => {
            let (name, count) = app
                .libs
                .libraries
                .get(*lib)
                .map(|l| (l.name.clone(), l.items.len()))
                .unwrap_or_default();
            card(
                "Delete library",
                column![
                    text(format!(
                        "Delete library \"{name}\" and its {count} image{}? This cannot be undone.",
                        if count == 1 { "" } else { "s" }
                    ))
                    .size(13),
                    dialog_buttons("Delete", true)
                ]
                .spacing(12),
                380.0,
            )
        }
        Dialog::Confirm { message, .. } => card(
            "Unsaved changes",
            column![
                text(message.as_str()).size(13),
                dialog_buttons("Discard changes", true)
            ]
            .spacing(12),
            380.0,
        ),
        Dialog::About => card(
            "About Visual Thinking",
            column![
                text(format!("Visual Thinking {}", env!("CARGO_PKG_VERSION"))).size(14),
                text("A vector canvas for thinking visually, with reusable image libraries.")
                    .size(12)
                    .color(gray(110)),
                space().height(6),
                row![
                    text("Author").size(13).width(80),
                    text("David Valin Cabrera").size(13)
                ],
                row![
                    text("Email").size(13).width(80),
                    text("hola@davidvalin.com").size(13)
                ],
                row![
                    text("Website").size(13).width(80),
                    text("www.davidvalin.com").size(13)
                ],
                space().height(6),
                row![button(text("Close").size(13))
                    .padding([5, 12])
                    .style(button::primary)
                    .on_press(Message::Dialog(DialogMsg::Cancel))],
            ]
            .spacing(6),
            380.0,
        ),
    }
}

fn settings_view(app: &App) -> E<'_> {
    let s = &app.settings;
    let mut pens = Column::new().spacing(6);
    pens = pens.push(
        row![
            text("Colour").size(11).color(gray(110)).width(40),
            text("Name").size(11).color(gray(110)).width(110),
            text("Opacity").size(11).color(gray(110)).width(130),
            text("Width").size(11).color(gray(110)).width(130)
        ]
        .spacing(8),
    );
    let n = s.highlighters.len();
    for (i, pen) in s.highlighters.iter().enumerate() {
        let pct = pen.opacity * 100.0;
        pens = pens.push(
            row![
                container(color_button(
                    pen.color,
                    ColorTarget::Pen(i),
                    "Pen colour",
                    app.pointer_window
                ))
                .width(40),
                text_input("Name", &pen.name)
                    .on_input(move |v| Message::Settings(SettingsMsg::PenName(i, v)))
                    .size(13)
                    .padding(4)
                    .width(110),
                row![
                    slider(5.0..=100.0, pct, move |v| Message::Settings(
                        SettingsMsg::PenOpacity(i, v)
                    ))
                    .width(80),
                    text(format!("{pct:.0}%")).size(11)
                ]
                .spacing(4)
                .align_y(Center)
                .width(130),
                row![
                    slider(4.0..=60.0, pen.width, move |v| Message::Settings(
                        SettingsMsg::PenWidth(i, v)
                    ))
                    .width(80),
                    text(format!("{:.0} px", pen.width)).size(11)
                ]
                .spacing(4)
                .align_y(Center)
                .width(130),
                button(text("✕").size(12))
                    .padding([2, 6])
                    .style(button::text)
                    .on_press_maybe(
                        (n > 1).then_some(Message::Settings(SettingsMsg::RemovePen(i)))
                    ),
            ]
            .spacing(8)
            .align_y(Center),
        );
    }
    pens = pens.push(
        row![
            button(text("Add pen").size(12))
                .padding([4, 8])
                .style(button::secondary)
                .on_press(Message::Settings(SettingsMsg::AddPen)),
            button(text("Restore default pens").size(12))
                .padding([4, 8])
                .style(button::secondary)
                .on_press(Message::Settings(SettingsMsg::RestorePens)),
        ]
        .spacing(8),
    );

    let mut eraser = Column::new().spacing(4);
    for mode in EraserMode::ALL {
        eraser = eraser.push(
            radio(mode.label(), mode, Some(s.eraser_mode), |m| {
                Message::Settings(SettingsMsg::EraserMode(m))
            })
            .size(16)
            .text_size(13),
        );
    }
    eraser = eraser.push(
        row![
            text("Eraser size").size(13),
            slider(2.0..=60.0, s.eraser_radius, |v| Message::Settings(
                SettingsMsg::EraserRadius(v)
            ))
            .width(160),
            text(format!("{:.0} px", s.eraser_radius)).size(12)
        ]
        .spacing(8)
        .align_y(Center),
    );

    let mut cursor = Row::new().spacing(14);
    for mode in CursorMode::ALL {
        cursor = cursor.push(
            radio(mode.label(), mode, Some(s.cursor), |m| {
                Message::Settings(SettingsMsg::Cursor(m))
            })
            .size(16)
            .text_size(13),
        );
    }
    let dot = row![
        text("Dot size").size(13),
        slider(1.0..=8.0, s.cursor_dot_size, |v| Message::Settings(
            SettingsMsg::DotSize(v)
        ))
        .width(120),
        text(format!("{:.0} px", s.cursor_dot_size)).size(12)
    ]
    .spacing(8)
    .align_y(Center);

    let body = column![
        section(
            "Highlighter pens",
            "Fat translucent markers. Pick one from the highlighter dropdown."
        ),
        pens,
        section("Eraser", ""),
        eraser,
        section("Drawing cursor", ""),
        cursor,
        dot,
        section("Canvas & export", ""),
        checkbox(s.show_grid)
            .label("Show grid on the canvas")
            .on_toggle(|g| Message::Settings(SettingsMsg::Grid(g)))
            .size(16)
            .text_size(13),
        row![
            text("PNG export scale").size(13),
            slider(0.5..=8.0, s.png_scale, |v| Message::Settings(
                SettingsMsg::PngScale(v)
            ))
            .step(0.5_f32)
            .width(120),
            text(format!("{:.1}×", s.png_scale)).size(12)
        ]
        .spacing(8)
        .align_y(Center),
        text(format!(
            "Saved automatically to {}",
            app.settings_path.display()
        ))
        .size(10)
        .color(gray(130)),
        row![button(text("Close").size(13))
            .padding([5, 12])
            .style(button::primary)
            .on_press(Message::Settings(SettingsMsg::Close))],
    ]
    .spacing(10);
    card(
        "Settings",
        scrollable(container(body).padding([0, 8])).height(Length::Fixed(560.0)),
        620.0,
    )
}

fn section<'a>(title: &'a str, sub: &'a str) -> E<'a> {
    let mut col = column![text(title).size(15)].spacing(2);
    if !sub.is_empty() {
        col = col.push(text(sub).size(11).color(gray(120)));
    }
    col.into()
}
