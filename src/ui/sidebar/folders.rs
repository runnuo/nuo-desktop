//! Folder controls and drag gestures that stay within the sidebar.

use super::*;
use crate::state::folders::folder_name_error;
use optics_app::ui::{CursorHint, LayoutOpts, PlaceOpts, Rect, TextBuf, key};

pub(super) struct FolderEditor {
    id: Option<String>,
    name: TextBuf,
    focus: bool,
    error: Option<&'static str>,
}

impl FolderEditor {
    fn new(folder: Option<&ThreadFolder>) -> Self {
        Self {
            id: folder.map(|folder| folder.id.clone()),
            name: TextBuf::new(512, folder.map_or("", |folder| folder.name.as_str())),
            focus: true,
            error: None,
        }
    }
}

pub(super) struct Drag {
    thread_id: String,
    folder_id: Option<String>,
    pinned: bool,
    start: (f32, f32),
    moved: bool,
    cancelled: bool,
}

impl Drag {
    pub(super) fn new(
        thread: &ThreadItem,
        folder: Option<&str>,
        pinned: bool,
        start: (f32, f32),
    ) -> Self {
        Self {
            thread_id: thread.id.clone(),
            folder_id: folder.map(str::to_owned),
            pinned,
            start,
            moved: false,
            cancelled: false,
        }
    }
}

impl ThreadList<'_> {
    pub(super) fn update_drag(&mut self, modal: bool) {
        if self.input.mouse_pressed(MouseButton::Left) {
            self.sidebar.drag = None;
        }
        if let Some(drag) = &mut self.sidebar.drag {
            let (x, y) = self.input.cursor();
            drag.moved |= (x - drag.start.0).hypot(y - drag.start.1) >= 5.;
            // Retain a cancelled gesture until release so it cannot become a click.
            drag.cancelled |= modal || self.input.pressed_keys().any(|ev| ev.key == key::ESCAPE);
        }
    }

    pub(super) fn dragging(&self) -> bool {
        self.sidebar
            .drag
            .as_ref()
            .is_some_and(|d| d.moved || d.cancelled)
    }

    pub(super) fn drop_on(&mut self, target: Response, folder: Option<&str>) {
        if target.hovered
            && self.input.mouse_released(MouseButton::Left)
            && let Some(drag) = &self.sidebar.drag
            && drag.moved
            && !drag.cancelled
            && (drag.pinned || drag.folder_id.as_deref() != folder)
        {
            self.actions.push(UserAction::MoveToFolder {
                thread_id: drag.thread_id.clone(),
                folder_id: folder.map(str::to_owned),
            });
        }
    }

    pub(super) fn heading(&mut self, f: &mut Frame<'_>, count: usize, wide: bool) {
        let p = self.p;
        let dragging = self
            .sidebar
            .drag
            .as_ref()
            .is_some_and(|d| d.moved && !d.cancelled);
        if dragging && self.input.mouse_down(MouseButton::Left) {
            f.set_cursor_hint(CursorHint::Grabbing);
        }
        f.row().items_center().height(32.).gap(4.).show(|f| {
            let (root, ()) = f
                .row()
                .id_label("threads_heading", "Threads")
                .disabled(!dragging)
                .height(30.)
                .flex(1.)
                .padding_xy(10., 0.)
                .gap(6.)
                .items_center()
                .corner_radii(metric::RADIUS)
                .style(Style::new().with_bg_hover(p.selection))
                .show(|f| {
                    f.text(if dragging {
                        "Move to top level"
                    } else {
                        "Threads"
                    })
                    .size(text::SMALL)
                    .weight(580.)
                    .color(if dragging { p.accent } else { p.faint })
                    .ellipsis()
                    .show();
                    if !dragging && count > 0 {
                        f.text(&count.to_string())
                            .size(text::MICRO)
                            .color(p.faint)
                            .show();
                    }
                });
            self.drop_on(root, None);
            if !dragging {
                let new = if wide {
                    f.action("New folder")
                        .id("new_folder")
                        .icon(self.icons.plus)
                        .subtle()
                        .height(28.)
                        .show()
                } else {
                    row_button(
                        self.hints,
                        f,
                        p,
                        "new_folder",
                        "New folder",
                        self.icons.plus,
                        false,
                    )
                };
                if new.clicked {
                    self.sidebar.editor = Some(FolderEditor::new(None));
                }
            }
        });
    }

    pub(super) fn edit_folder(&mut self, f: &mut Frame<'_>, modal: bool) -> bool {
        let Some(editor) = &mut self.sidebar.editor else {
            return false;
        };
        let p = self.p;
        let (apply, cancel) = f.row().gap(2.).items_center().show_flat(|f| {
            let focus = std::mem::take(&mut editor.focus);
            if focus {
                f.focus("folder_name");
            }
            let field = f
                .field("folder_name", &mut editor.name)
                .placeholder("Folder name")
                .height(32.)
                .flex(1.)
                .style(crate::ui::overlays::field_style(p))
                .show();
            if focus {
                f.textedit_set_selection("folder_name", 0, editor.name.as_str().len() as u32);
            }
            if field.changed {
                editor.error = None;
            }
            let apply = row_button(
                self.hints,
                f,
                p,
                "save_folder",
                "Save folder",
                self.icons.check,
                false,
            );
            let cancel = row_button(
                self.hints,
                f,
                p,
                "cancel_folder",
                "Cancel folder edit",
                self.icons.close,
                false,
            );
            (
                apply.clicked || (field.submitted && self.input.preedit().is_none()),
                cancel.clicked,
            )
        });
        if !modal && (cancel || self.input.pressed_keys().any(|ev| ev.key == key::ESCAPE)) {
            self.sidebar.editor = None;
            return false;
        }
        if apply && !modal {
            let name = editor.name.as_str().trim().to_owned();
            editor.error = folder_name_error(self.folders, editor.id.as_deref(), &name);
            if editor.error.is_none() {
                self.actions.push(match editor.id.take() {
                    Some(id) => UserAction::RenameFolder { id, name },
                    None => UserAction::CreateFolder(name),
                });
                self.sidebar.editor = None;
                return true;
            }
        }
        if let Some(error) = editor.error {
            f.text(error)
                .size(text::SMALL)
                .color(p.danger)
                .wrap(true)
                .show();
        }
        false
    }

    pub(super) fn folder_header(
        &mut self,
        f: &mut Frame<'_>,
        folder: &ThreadFolder,
        count: usize,
        collapsed: bool,
        can_toggle: bool,
    ) -> bool {
        const MENU: &str = "folder_menu";
        let p = self.p;
        let icons = self.icons;
        let dragging = self.dragging();
        let (header, button) = f.row().items_center().gap(2.).show_flat(|f| {
            let (header, ()) = f
                .row()
                .id_label("folder", &folder.name)
                .height(32.)
                .flex(1.)
                .items_center()
                .gap(6.)
                .padding_xy(8., 0.)
                .corner_radii(metric::RADIUS)
                .style(Style::new().with_bg_hover(if dragging { p.selection } else { p.hover }))
                .show(|f| {
                    f.push_style(Style::new().with_fg(if dragging {
                        p.accent
                    } else {
                        p.icon_muted
                    }));
                    f.icon(icons.folder, 15.);
                    f.text(&folder.name)
                        .size(text::UI)
                        .weight(530.)
                        .color(p.text)
                        .ellipsis()
                        .flex(1.)
                        .show();
                    f.text(&count.to_string())
                        .size(text::MICRO)
                        .color(p.faint)
                        .show();
                    if can_toggle {
                        f.icon(if collapsed { icons.right } else { icons.down }, 12.);
                    }
                    f.pop_style();
                });
            let button = row_button(
                self.hints,
                f,
                p,
                "folder_options",
                &format!("Folder options for {}", folder.name),
                icons.more,
                dragging,
            );
            (header, button)
        });
        header.hint(self.hints, &folder.name);
        self.drop_on(header, Some(&folder.id));
        if button.clicked {
            f.place_toggle(MENU);
        }
        if f.place_is_open(MENU) {
            let items = [
                MenuItem::new("Rename folder").icon(icons.compose),
                MenuItem::new("Remove folder").icon(icons.trash),
            ];
            match PopupMenu::new(MENU)
                .width(202.)
                .show(f, button.rect, &items)
            {
                Some(0) => self.sidebar.editor = Some(FolderEditor::new(Some(folder))),
                Some(1) => {
                    self.actions
                        .push(UserAction::RemoveFolder(folder.id.clone()));
                    if self.sidebar.editor.as_ref().and_then(|e| e.id.as_ref()) == Some(&folder.id)
                    {
                        self.sidebar.editor = None;
                    }
                }
                _ => {}
            }
        }
        !dragging && can_toggle && header.clicked
    }

    pub(super) fn folder_picker(
        &mut self,
        f: &mut Frame<'_>,
        anchor: Rect,
        thread: &ThreadItem,
        current: Option<&str>,
    ) {
        let p = self.p;
        let mut opts = PlaceOpts::anchored(anchor);
        let rows = self
            .folders
            .len()
            .saturating_sub(usize::from(current.is_some()));
        opts.layout = LayoutOpts {
            width: 240.,
            padding: 6.0.into(),
            bg: p.dialog_fill,
            corner_radii: 12.0.into(),
            shadow: p.overlay_shadow,
            cross: Align::Stretch,
            ..Default::default()
        };
        f.place("folder_picker", &opts, |f| {
            f.scroll_area("destinations")
                .height(34. * rows.min(6) as f32)
                .show(|f| {
                    f.column().cross(Align::Stretch).show(|f| {
                        for folder in self
                            .folders
                            .iter()
                            .filter(|folder| Some(folder.id.as_str()) != current)
                        {
                            let response = nav_row(
                                f,
                                p,
                                &folder.id,
                                self.icons.folder,
                                &folder.name,
                                false,
                                None,
                            );
                            if response.hint(self.hints, &folder.name).clicked {
                                self.actions.push(UserAction::MoveToFolder {
                                    thread_id: thread.id.clone(),
                                    folder_id: Some(folder.id.clone()),
                                });
                                f.place_close("folder_picker");
                            }
                        }
                    });
                });
        });
    }
}
