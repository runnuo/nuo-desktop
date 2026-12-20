//! Global shortcut classification at optics' pre-fold `on_event` seam.
//!
//! Claiming chords here (returning `false` from the event filter) keeps them
//! from being typed into a focused composer before the frame is built. The
//! translated [`GlobalShortcut`] is queued back to the main thread and applied
//! as a regular [`crate::state::UserAction`].

use optics_window::sys as wsys;

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum GlobalShortcut {
    OpenPalette,
    NewThread,
    OpenSettings,
    ToggleSidebar,
    ToggleInspector,
    OpenModelPicker,
    ToggleFind,
    CloseTab,
    ReopenClosedTab,
    NextTab,
    PrevTab,
    SelectTab(usize),
}

/// Inspect one raw event; returns `Some(shortcut)` when the event was claimed.
pub fn classify(ev: &wsys::optics_window_event) -> Option<GlobalShortcut> {
    let kp = optics_window::event::key_press(ev)?;
    if kp.repeat || !kp.primary() {
        return None;
    }
    if kp.alt {
        if !kp.shift && kp.key == 'b' as i32 {
            return Some(GlobalShortcut::ToggleInspector);
        }
        return None;
    }
    if kp.shift {
        if kp.key == 't' as i32 {
            return Some(GlobalShortcut::ReopenClosedTab);
        }
        if kp.key == 'b' as i32 {
            return Some(GlobalShortcut::ToggleInspector);
        }
        if kp.key == wsys::OPTICS_WINDOW_KEY_TAB as i32 {
            return Some(GlobalShortcut::PrevTab);
        }
        return None;
    }
    match kp.key {
        key if key == 'k' as i32 => Some(GlobalShortcut::OpenPalette),
        key if key == 'n' as i32 => Some(GlobalShortcut::NewThread),
        key if key == ',' as i32 => Some(GlobalShortcut::OpenSettings),
        key if key == 'b' as i32 => Some(GlobalShortcut::ToggleSidebar),
        key if key == 'm' as i32 => Some(GlobalShortcut::OpenModelPicker),
        key if key == 'f' as i32 => Some(GlobalShortcut::ToggleFind),
        key if key == 'w' as i32 => Some(GlobalShortcut::CloseTab),
        key if key == wsys::OPTICS_WINDOW_KEY_TAB as i32 => Some(GlobalShortcut::NextTab),
        key if key == '1' as i32 => Some(GlobalShortcut::SelectTab(0)),
        key if key == '2' as i32 => Some(GlobalShortcut::SelectTab(1)),
        key if key == '3' as i32 => Some(GlobalShortcut::SelectTab(2)),
        key if key == '4' as i32 => Some(GlobalShortcut::SelectTab(3)),
        key if key == '5' as i32 => Some(GlobalShortcut::SelectTab(4)),
        key if key == '6' as i32 => Some(GlobalShortcut::SelectTab(5)),
        key if key == '7' as i32 => Some(GlobalShortcut::SelectTab(6)),
        key if key == '8' as i32 => Some(GlobalShortcut::SelectTab(7)),
        key if key == '9' as i32 => Some(GlobalShortcut::SelectTab(8)),
        _ => None,
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn key_event(key: i32, mods: u32) -> wsys::optics_window_event {
        wsys::optics_window_event {
            type_: wsys::optics_window_event_type::OPTICS_WINDOW_EVENT_KEY,
            flags: 0,
            sequence: 1,
            __bindgen_anon_1: wsys::optics_window_event__bindgen_ty_1 {
                keyboard: wsys::optics_window_event_keyboard {
                    key,
                    pressed: true,
                    repeat: false,
                    mods,
                },
            },
        }
    }

    #[test]
    fn primary_chords_map_to_global_shortcuts() {
        assert_eq!(
            classify(&key_event('k' as i32, wsys::OPTICS_WINDOW_MOD_CTRL)),
            Some(GlobalShortcut::OpenPalette)
        );
        assert_eq!(
            classify(&key_event('m' as i32, wsys::OPTICS_WINDOW_MOD_SUPER)),
            Some(GlobalShortcut::OpenModelPicker)
        );
        assert_eq!(
            classify(&key_event(
                wsys::OPTICS_WINDOW_KEY_TAB as i32,
                wsys::OPTICS_WINDOW_MOD_CTRL | wsys::OPTICS_WINDOW_MOD_SHIFT
            )),
            Some(GlobalShortcut::PrevTab)
        );
        assert_eq!(
            classify(&key_event('3' as i32, wsys::OPTICS_WINDOW_MOD_CTRL)),
            Some(GlobalShortcut::SelectTab(2))
        );
    }

    #[test]
    fn plain_keys_and_non_key_events_are_not_claimed() {
        assert_eq!(classify(&key_event('k' as i32, 0)), None);
        let mut ev = key_event('k' as i32, wsys::OPTICS_WINDOW_MOD_CTRL);
        ev.type_ = wsys::optics_window_event_type::OPTICS_WINDOW_EVENT_CLOSE;
        assert_eq!(classify(&ev), None);
    }
}
