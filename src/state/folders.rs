//! Desktop-only session folders. The backend remains authoritative for threads.

use super::{AppState, BackendCmd, ThreadFolder, UserAction};
use optics_app::ui::patterns::ToastLevel;
use std::collections::HashSet;

fn invalid_name(name: &str) -> Option<&'static str> {
    if name.is_empty() {
        Some("Enter a folder name.")
    } else if name.chars().any(char::is_control) {
        Some("Use a single line without control characters.")
    } else if name.chars().count() > 80 {
        Some("Use 80 characters or fewer.")
    } else {
        None
    }
}

pub(crate) fn folder_name_error(
    folders: &[ThreadFolder],
    except_id: Option<&str>,
    name: &str,
) -> Option<&'static str> {
    let name = name.trim();
    if let Some(error) = invalid_name(name) {
        return Some(error);
    }
    let key = name.to_lowercase();
    folders
        .iter()
        .any(|folder| Some(folder.id.as_str()) != except_id && folder.name.to_lowercase() == key)
        .then_some("A folder with this name already exists.")
}

/// Keep the first valid folder and membership in display order. An unloaded
/// backend may own any of these threads, so a missing list entry is harmless.
pub(crate) fn sanitize(folders: &mut Vec<ThreadFolder>) {
    let mut ids = HashSet::new();
    let mut names = HashSet::new();
    let mut threads = HashSet::new();
    folders.retain_mut(|folder| {
        folder.name = folder.name.trim().to_owned();
        if folder.id.trim().is_empty()
            || invalid_name(&folder.name).is_some()
            || ids.contains(&folder.id)
            || !names.insert(folder.name.to_lowercase())
        {
            return false;
        }
        ids.insert(folder.id.clone());
        folder
            .threads
            .retain(|id| !id.trim().is_empty() && threads.insert(id.clone()));
        true
    });
}

pub(super) fn remove_thread(state: &mut AppState, thread_id: &str) {
    for folder in &mut state.thread_folders {
        folder.threads.retain(|id| id != thread_id);
    }
}

pub(super) fn apply(state: &mut AppState, action: UserAction) -> Vec<BackendCmd> {
    match action {
        UserAction::CreateFolder(name) => {
            if let Some(error) = folder_name_error(&state.thread_folders, None, &name) {
                state.toast(error, ToastLevel::Warning);
                return vec![];
            }
            state.thread_folders.push(ThreadFolder {
                id: uuid::Uuid::new_v4().to_string(),
                name: name.trim().to_owned(),
                threads: Vec::new(),
            });
        }
        UserAction::RenameFolder { id, name } => {
            if let Some(error) = folder_name_error(&state.thread_folders, Some(&id), &name) {
                state.toast(error, ToastLevel::Warning);
                return vec![];
            }
            let Some(folder) = state.thread_folders.iter_mut().find(|f| f.id == id) else {
                return vec![];
            };
            if folder.name == name.trim() {
                return vec![];
            }
            folder.name = name.trim().to_owned();
        }
        UserAction::RemoveFolder(id) => {
            let Some(index) = state.thread_folders.iter().position(|f| f.id == id) else {
                return vec![];
            };
            state.thread_folders.remove(index);
            state.collapsed_folders.remove(&id);
        }
        UserAction::MoveToFolder {
            thread_id,
            folder_id,
        } => {
            if !state.threads.iter().any(|thread| thread.id == thread_id) {
                return vec![];
            }
            // Validate the destination before removing the old placement. A
            // context menu can outlive the session or the folder it displays.
            let target = if let Some(id) = folder_id {
                let Some(index) = state.thread_folders.iter().position(|f| f.id == id) else {
                    return vec![];
                };
                state.collapsed_folders.remove(&id);
                Some(index)
            } else {
                None
            };
            state.pinned_threads.retain(|id| id != &thread_id);
            remove_thread(state, &thread_id);
            if let Some(index) = target {
                state.thread_folders[index].threads.push(thread_id);
            }
        }
        _ => return vec![],
    }
    vec![BackendCmd::SaveConfig(state.config_snapshot())]
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::state::{
        StartupMode, ThreadItem, UiEvent,
        reducer::{apply_action, apply_event},
    };

    fn state() -> AppState {
        let mut state = AppState::new(&StartupMode::Local, None, vec![]);
        state.threads.push(ThreadItem {
            id: "one".into(),
            title: "Review".into(),
            workspace: "/project".into(),
            status: "Idle".into(),
            message_count: 3,
            updated_at: 1,
        });
        state
    }

    fn create(state: &mut AppState, name: &str) -> String {
        let commands = apply_action(state, UserAction::CreateFolder(name.into()));
        assert!(matches!(commands.as_slice(), [BackendCmd::SaveConfig(_)]));
        state.thread_folders.last().unwrap().id.clone()
    }

    fn move_to(id: Option<&str>) -> UserAction {
        UserAction::MoveToFolder {
            thread_id: "one".into(),
            folder_id: id.map(str::to_owned),
        }
    }

    #[test]
    fn names_are_trimmed_unique_and_editable_without_changing_ids() {
        let mut state = state();
        let id = create(&mut state, "  Work  ");
        assert!(uuid::Uuid::parse_str(&id).is_ok());
        assert_eq!(state.thread_folders[0].name, "Work");
        for name in [" ", "work", "A\nB", &"x".repeat(81)] {
            assert!(apply_action(&mut state, UserAction::CreateFolder(name.into())).is_empty());
        }
        create(&mut state, "Notes");
        let rename = |name: &str| UserAction::RenameFolder {
            id: id.clone(),
            name: name.into(),
        };
        assert!(apply_action(&mut state, rename(" notes ")).is_empty());
        let commands = apply_action(&mut state, rename(" WORK "));
        assert!(matches!(commands.as_slice(), [BackendCmd::SaveConfig(_)]));
        assert_eq!(state.thread_folders[0].id, id);
        assert_eq!(state.thread_folders[0].name, "WORK");
        assert_eq!(state.thread_folders.len(), 2);
    }

    #[test]
    fn moving_and_removing_folders_preserve_session_workspace_and_draft() {
        let mut state = state();
        let threads = state.threads.clone();
        state.session.thread_id = Some("one".into());
        state.composer_buf.set("unfinished");
        let first = create(&mut state, "First");
        let second = create(&mut state, "Second");
        apply_action(&mut state, move_to(Some(&first)));
        state.toggle_pin("one");
        state.collapsed_folders.insert(second.clone());
        assert!(apply_action(&mut state, move_to(Some("missing"))).is_empty());
        assert!(state.is_pinned("one"));
        assert_eq!(state.thread_folders[0].threads, ["one"]);
        let commands = apply_action(&mut state, move_to(Some(&second)));
        let [BackendCmd::SaveConfig(config)] = commands.as_slice() else {
            panic!("moving a thread should only save desktop preferences");
        };
        assert!(!state.collapsed_folders.contains(&second));
        assert!(!state.is_pinned("one"));
        assert!(state.thread_folders[0].threads.is_empty());
        assert_eq!(state.thread_folders[1].threads, ["one"]);
        let restored = AppState::with_config(&StartupMode::Local, None, config.clone());
        assert_eq!(restored.thread_folders, state.thread_folders);
        state.collapsed_folders.insert(second.clone());
        let commands = apply_action(&mut state, UserAction::RemoveFolder(second.clone()));
        assert!(matches!(commands.as_slice(), [BackendCmd::SaveConfig(_)]));
        assert!(!state.collapsed_folders.contains(&second));
        assert_eq!(state.thread_folders.len(), 1);
        assert_eq!(state.threads, threads);
        assert_eq!(state.session.thread_id.as_deref(), Some("one"));
        assert_eq!(state.composer_buf.as_str(), "unfinished");
    }

    #[test]
    fn moving_out_and_confirmed_thread_removal_clear_membership() {
        let mut state = state();
        let folder = create(&mut state, "Work");
        apply_action(&mut state, move_to(Some(&folder)));
        state.toggle_pin("one");
        apply_action(&mut state, move_to(None));
        assert!(!state.is_pinned("one"));
        assert!(state.thread_folders[0].threads.is_empty());
        apply_action(&mut state, move_to(Some(&folder)));
        apply_action(&mut state, UserAction::RequestDelete("one".into()));
        assert_eq!(state.thread_folders[0].threads, ["one"]);
        apply_event(&mut state, UiEvent::ThreadRemoved("one".into()));
        assert!(state.thread_folders[0].threads.is_empty());
        assert!(apply_action(&mut state, move_to(Some(&folder))).is_empty());
    }
}
