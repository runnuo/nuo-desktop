//! Application-owned vector icon set (Optics intentionally ships no icon pack;
//! ADR-0174). Every icon is drawn as stroked geometry in a 24×24 box and
//! registered once per `optics_ui` context on the first frame.

use optics_ui::{Frame, IconId, IconPath, VectorIcon};

/// Registered icon identifiers retained on [`crate::state::AppState`].
#[derive(Debug, Clone, Copy, Default)]
pub struct IconSet {
    initialized: bool,
    pub brand: IconId,
    pub home: IconId,
    pub sidebar: IconId,
    pub panel: IconId,
    pub plus: IconId,
    pub search: IconId,
    pub settings: IconId,
    pub model: IconId,
    pub folder: IconId,
    pub trash: IconId,
    pub pin: IconId,
    pub close: IconId,
    pub send: IconId,
    pub stop: IconId,
    pub copy: IconId,
    pub refresh: IconId,
    pub plug: IconId,
    pub tasks: IconId,
    pub queue: IconId,
    pub info: IconId,
    pub attach: IconId,
    pub command: IconId,
    pub export: IconId,
    pub up: IconId,
    pub down: IconId,
    pub star: IconId,
    pub more: IconId,
}

impl IconSet {
    /// Register every icon on the context the first time a frame is built.
    pub fn ensure(&mut self, frame: &mut Frame<'_>) {
        if self.initialized {
            return;
        }
        self.brand = register(frame, brand_icon());
        self.home = register(frame, home_icon());
        self.sidebar = register(frame, sidebar_icon());
        self.panel = register(frame, panel_icon());
        self.plus = register(frame, plus_icon());
        self.search = register(frame, search_icon());
        self.settings = register(frame, settings_icon());
        self.model = register(frame, model_icon());
        self.folder = register(frame, folder_icon());
        self.trash = register(frame, trash_icon());
        self.pin = register(frame, pin_icon());
        self.close = register(frame, close_icon());
        self.send = register(frame, send_icon());
        self.stop = register(frame, stop_icon());
        self.copy = register(frame, copy_icon());
        self.refresh = register(frame, refresh_icon());
        self.plug = register(frame, plug_icon());
        self.tasks = register(frame, tasks_icon());
        self.queue = register(frame, queue_icon());
        self.info = register(frame, info_icon());
        self.attach = register(frame, attach_icon());
        self.command = register(frame, command_icon());
        self.export = register(frame, export_icon());
        self.up = register(frame, up_icon());
        self.down = register(frame, down_icon());
        self.star = register(frame, star_icon());
        self.more = register(frame, more_icon());
        self.initialized = true;
    }
}

fn register(frame: &mut Frame<'_>, icon: VectorIcon) -> IconId {
    frame.register_icon(&icon).unwrap_or(IconId::NONE)
}

fn stroke(path: IconPath) -> VectorIcon {
    VectorIcon::new().stroke(path)
}

fn brand_icon() -> VectorIcon {
    stroke(
        IconPath::new()
            .move_to(5.0, 19.0)
            .line_to(5.0, 5.0)
            .line_to(19.0, 19.0)
            .line_to(19.0, 5.0)
            .close(),
    )
}

fn home_icon() -> VectorIcon {
    stroke(
        IconPath::new()
            .move_to(3.5, 11.0)
            .line_to(12.0, 3.5)
            .line_to(20.5, 11.0)
            .move_to(5.5, 9.5)
            .line_to(5.5, 20.0)
            .line_to(18.5, 20.0)
            .line_to(18.5, 9.5),
    )
}

fn sidebar_icon() -> VectorIcon {
    stroke(
        IconPath::new()
            .move_to(3.5, 4.5)
            .line_to(20.5, 4.5)
            .line_to(20.5, 19.5)
            .line_to(3.5, 19.5)
            .close()
            .move_to(9.0, 4.5)
            .line_to(9.0, 19.5),
    )
}

fn panel_icon() -> VectorIcon {
    stroke(
        IconPath::new()
            .move_to(3.5, 4.5)
            .line_to(20.5, 4.5)
            .line_to(20.5, 19.5)
            .line_to(3.5, 19.5)
            .close()
            .move_to(15.0, 4.5)
            .line_to(15.0, 19.5),
    )
}

fn plus_icon() -> VectorIcon {
    stroke(
        IconPath::new()
            .move_to(12.0, 5.0)
            .line_to(12.0, 19.0)
            .move_to(5.0, 12.0)
            .line_to(19.0, 12.0),
    )
}

fn close_icon() -> VectorIcon {
    stroke(
        IconPath::new()
            .move_to(6.0, 6.0)
            .line_to(18.0, 18.0)
            .move_to(18.0, 6.0)
            .line_to(6.0, 18.0),
    )
}

fn search_icon() -> VectorIcon {
    stroke(
        IconPath::new()
            .circle(10.5, 10.5, 6.0)
            .move_to(15.0, 15.0)
            .line_to(20.0, 20.0),
    )
}

fn settings_icon() -> VectorIcon {
    stroke(
        IconPath::new()
            .circle(12.0, 12.0, 3.0)
            .move_to(12.0, 2.5)
            .line_to(12.0, 5.0)
            .move_to(12.0, 19.0)
            .line_to(12.0, 21.5)
            .move_to(2.5, 12.0)
            .line_to(5.0, 12.0)
            .move_to(19.0, 12.0)
            .line_to(21.5, 12.0)
            .move_to(5.2, 5.2)
            .line_to(7.0, 7.0)
            .move_to(17.0, 17.0)
            .line_to(18.8, 18.8)
            .move_to(18.8, 5.2)
            .line_to(17.0, 7.0)
            .move_to(7.0, 17.0)
            .line_to(5.2, 18.8),
    )
}

fn model_icon() -> VectorIcon {
    stroke(
        IconPath::new()
            .move_to(5.0, 6.0)
            .line_to(19.0, 6.0)
            .line_to(19.0, 12.0)
            .line_to(5.0, 12.0)
            .close()
            .move_to(9.0, 12.0)
            .line_to(9.0, 16.0)
            .move_to(15.0, 12.0)
            .line_to(15.0, 16.0)
            .move_to(7.0, 19.0)
            .line_to(17.0, 19.0),
    )
}

fn folder_icon() -> VectorIcon {
    stroke(
        IconPath::new()
            .move_to(3.0, 6.5)
            .line_to(9.5, 6.5)
            .line_to(11.5, 8.5)
            .line_to(21.0, 8.5)
            .line_to(21.0, 18.0)
            .line_to(3.0, 18.0)
            .close(),
    )
}

fn trash_icon() -> VectorIcon {
    stroke(
        IconPath::new()
            .move_to(4.0, 7.0)
            .line_to(20.0, 7.0)
            .move_to(9.0, 7.0)
            .line_to(9.0, 4.5)
            .line_to(15.0, 4.5)
            .line_to(15.0, 7.0)
            .move_to(6.0, 7.0)
            .line_to(7.0, 20.0)
            .line_to(17.0, 20.0)
            .line_to(18.0, 7.0)
            .move_to(10.0, 11.0)
            .line_to(10.0, 16.5)
            .move_to(14.0, 11.0)
            .line_to(14.0, 16.5),
    )
}

fn pin_icon() -> VectorIcon {
    stroke(
        IconPath::new()
            .move_to(8.0, 3.5)
            .line_to(16.0, 3.5)
            .line_to(15.0, 9.0)
            .line_to(18.0, 12.0)
            .line_to(6.0, 12.0)
            .line_to(9.0, 9.0)
            .close()
            .move_to(12.0, 12.0)
            .line_to(12.0, 20.5),
    )
}

fn send_icon() -> VectorIcon {
    stroke(
        IconPath::new()
            .move_to(12.0, 19.0)
            .line_to(12.0, 5.0)
            .move_to(6.5, 10.5)
            .line_to(12.0, 5.0)
            .line_to(17.5, 10.5),
    )
}

fn stop_icon() -> VectorIcon {
    VectorIcon::new().fill(
        IconPath::new()
            .move_to(8.0, 8.0)
            .line_to(16.0, 8.0)
            .line_to(16.0, 16.0)
            .line_to(8.0, 16.0)
            .close(),
    )
}

fn copy_icon() -> VectorIcon {
    stroke(
        IconPath::new()
            .move_to(9.0, 9.0)
            .line_to(19.0, 9.0)
            .line_to(19.0, 20.0)
            .line_to(9.0, 20.0)
            .close()
            .move_to(5.0, 15.0)
            .line_to(5.0, 4.0)
            .line_to(15.0, 4.0),
    )
}

fn refresh_icon() -> VectorIcon {
    stroke(
        IconPath::new()
            .move_to(19.0, 8.0)
            .line_to(19.0, 4.0)
            .line_to(15.0, 4.0)
            .move_to(19.0, 4.5)
            .line_to(15.0, 7.0)
            .move_to(5.0, 16.0)
            .line_to(5.0, 20.0)
            .line_to(9.0, 20.0)
            .move_to(5.0, 19.5)
            .line_to(9.0, 17.0),
    )
}

fn plug_icon() -> VectorIcon {
    stroke(
        IconPath::new()
            .move_to(9.0, 3.5)
            .line_to(9.0, 8.0)
            .move_to(15.0, 3.5)
            .line_to(15.0, 8.0)
            .move_to(6.5, 8.0)
            .line_to(17.5, 8.0)
            .line_to(17.5, 12.0)
            .line_to(12.0, 16.0)
            .line_to(6.5, 12.0)
            .close()
            .move_to(12.0, 16.0)
            .line_to(12.0, 20.5),
    )
}

fn tasks_icon() -> VectorIcon {
    stroke(
        IconPath::new()
            .move_to(5.0, 7.0)
            .line_to(7.0, 9.0)
            .line_to(10.0, 5.5)
            .move_to(13.0, 7.0)
            .line_to(19.0, 7.0)
            .move_to(5.0, 13.0)
            .line_to(7.0, 15.0)
            .line_to(10.0, 11.5)
            .move_to(13.0, 13.0)
            .line_to(19.0, 13.0)
            .move_to(7.0, 19.0)
            .line_to(19.0, 19.0),
    )
}

fn queue_icon() -> VectorIcon {
    stroke(
        IconPath::new()
            .move_to(4.0, 6.0)
            .line_to(20.0, 6.0)
            .move_to(4.0, 12.0)
            .line_to(20.0, 12.0)
            .move_to(4.0, 18.0)
            .line_to(15.0, 18.0),
    )
}

fn info_icon() -> VectorIcon {
    stroke(
        IconPath::new()
            .circle(12.0, 12.0, 8.5)
            .move_to(12.0, 11.0)
            .line_to(12.0, 16.5)
            .move_to(12.0, 7.5)
            .line_to(12.0, 8.0),
    )
}

fn attach_icon() -> VectorIcon {
    stroke(
        IconPath::new()
            .move_to(16.0, 7.5)
            .line_to(9.0, 14.5)
            .quad_to(6.5, 17.0, 9.0, 19.0)
            .quad_to(11.5, 21.0, 14.0, 18.5)
            .line_to(19.5, 13.0)
            .quad_to(22.5, 9.5, 19.0, 6.0)
            .quad_to(16.0, 3.0, 12.5, 6.0)
            .line_to(5.5, 13.0),
    )
}

fn command_icon() -> VectorIcon {
    stroke(
        IconPath::new()
            .move_to(9.0, 6.0)
            .line_to(6.0, 9.0)
            .line_to(9.0, 12.0)
            .line_to(6.0, 15.0)
            .line_to(9.0, 18.0)
            .move_to(12.0, 18.0)
            .line_to(18.0, 18.0)
            .move_to(14.0, 7.0)
            .line_to(18.0, 7.0),
    )
}

fn export_icon() -> VectorIcon {
    stroke(
        IconPath::new()
            .move_to(12.0, 3.5)
            .line_to(12.0, 14.0)
            .move_to(7.5, 9.5)
            .line_to(12.0, 14.0)
            .line_to(16.5, 9.5)
            .move_to(5.0, 16.0)
            .line_to(5.0, 20.0)
            .line_to(19.0, 20.0)
            .line_to(19.0, 16.0),
    )
}

fn up_icon() -> VectorIcon {
    stroke(
        IconPath::new()
            .move_to(5.0, 15.0)
            .line_to(12.0, 8.0)
            .line_to(19.0, 15.0),
    )
}

fn down_icon() -> VectorIcon {
    stroke(
        IconPath::new()
            .move_to(5.0, 9.0)
            .line_to(12.0, 16.0)
            .line_to(19.0, 9.0),
    )
}

fn star_icon() -> VectorIcon {
    stroke(
        IconPath::new()
            .move_to(12.0, 4.0)
            .line_to(14.6, 9.3)
            .line_to(20.4, 10.1)
            .line_to(16.2, 14.2)
            .line_to(17.2, 20.0)
            .line_to(12.0, 17.2)
            .line_to(6.8, 20.0)
            .line_to(7.8, 14.2)
            .line_to(3.6, 10.1)
            .line_to(9.4, 9.3)
            .close(),
    )
}

fn more_icon() -> VectorIcon {
    stroke(
        IconPath::new()
            .circle(6.0, 12.0, 1.0)
            .circle(12.0, 12.0, 1.0)
            .circle(18.0, 12.0, 1.0),
    )
}
