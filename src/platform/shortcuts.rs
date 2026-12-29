//! Global shortcut classification at optics' pre-fold `on_event` seam.
//!
//! Claiming chords here (returning `false` from the event filter) keeps them
//! from being typed into a focused composer before the frame is built. The
//! translated [`GlobalShortcut`] is queued back to the main thread and applied
//! as a regular [`crate::state::UserAction`].

use optics_app::{ui::key, window::event::KeyPress};

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum GlobalShortcut {
    OpenPalette,
    OpenMarketplace,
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

/// Only claim primary chords on the initial key-down edge.
pub fn classify(press: KeyPress) -> Option<GlobalShortcut> {
    if press.repeat || !press.primary() {
        return None;
    }
    if press.key == key::TAB && !press.alt {
        return Some(if press.shift {
            GlobalShortcut::PrevTab
        } else {
            GlobalShortcut::NextTab
        });
    }
    let key = char::from_u32(press.key as u32)?;
    match (press.alt, press.shift, key) {
        (true, false, 'b') | (false, true, 'b') => Some(GlobalShortcut::ToggleInspector),
        (false, true, 'x' | 'X') => Some(GlobalShortcut::OpenMarketplace),
        (false, true, 't') => Some(GlobalShortcut::ReopenClosedTab),
        (false, false, 'k') => Some(GlobalShortcut::OpenPalette),
        (false, false, 'n') => Some(GlobalShortcut::NewThread),
        (false, false, ',') => Some(GlobalShortcut::OpenSettings),
        (false, false, 'b') => Some(GlobalShortcut::ToggleSidebar),
        (false, false, 'm') => Some(GlobalShortcut::OpenModelPicker),
        (false, false, 'f') => Some(GlobalShortcut::ToggleFind),
        (false, false, 'w') => Some(GlobalShortcut::CloseTab),
        (false, false, '1'..='9') => Some(GlobalShortcut::SelectTab(key as usize - '1' as usize)),
        _ => None,
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn ctrl(key: i32) -> KeyPress {
        KeyPress {
            key,
            repeat: false,
            shift: false,
            ctrl: true,
            alt: false,
            super_key: false,
        }
    }

    #[test]
    fn primary_chords_map_to_global_shortcuts() {
        assert_eq!(
            classify(ctrl('k' as i32)),
            Some(GlobalShortcut::OpenPalette)
        );
        assert_eq!(
            classify(KeyPress {
                ctrl: false,
                super_key: true,
                ..ctrl('m' as i32)
            }),
            Some(GlobalShortcut::OpenModelPicker)
        );
        assert_eq!(classify(ctrl(key::TAB)), Some(GlobalShortcut::NextTab));
        assert_eq!(
            classify(KeyPress {
                shift: true,
                ..ctrl(key::TAB)
            }),
            Some(GlobalShortcut::PrevTab)
        );
        for n in 1..=9 {
            assert_eq!(
                classify(ctrl('0' as i32 + n)),
                Some(GlobalShortcut::SelectTab(n as usize - 1))
            );
        }
    }

    #[test]
    fn extension_shortcut_leaves_cut_and_repeated_keys_alone() {
        for key in ['x', 'X'] {
            let press = KeyPress {
                shift: true,
                ..ctrl(key as i32)
            };
            assert_eq!(classify(press), Some(GlobalShortcut::OpenMarketplace));
            assert_eq!(
                classify(KeyPress {
                    repeat: true,
                    ..press
                }),
                None
            );
            assert_eq!(classify(KeyPress { alt: true, ..press }), None);
            assert_eq!(
                classify(KeyPress {
                    shift: false,
                    ..press
                }),
                None
            );
        }
    }

    #[test]
    fn ordinary_input_repeats_and_unbound_chords_are_not_claimed() {
        let k = ctrl('k' as i32);
        assert_eq!(classify(KeyPress { ctrl: false, ..k }), None);
        assert_eq!(classify(KeyPress { repeat: true, ..k }), None);
        assert_eq!(classify(KeyPress { alt: true, ..k }), None);
        assert_eq!(classify(ctrl('0' as i32)), None);
    }
}
