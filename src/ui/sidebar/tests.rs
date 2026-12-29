use super::*;
use crate::state::{ActiveBackendKind, ConnectionState, StartupMode, reducer::apply_action};
use crate::ui::{build, tests::click_named};
use optics_app::ui::{Rect, Ui, key};

fn input() -> Input {
    Input::new((1118., 740.), 1. / 60.)
}

fn workbench() -> (Ui, AppState) {
    let ui = Ui::headless().unwrap();
    let mut state = AppState::new(&StartupMode::Local, None, vec![]);
    state.connection = ConnectionState::Ready {
        kind: ActiveBackendKind::Local,
        endpoint: "local".into(),
    };
    for (id, title, count) in [("a", "Notes", 2), ("b", "Ideas", 1), ("c", "Hidden", 0)] {
        state.threads.push(ThreadItem {
            id: id.into(),
            title: title.into(),
            workspace: "/projects/internal".into(),
            status: "idle".into(),
            message_count: count,
            updated_at: 0,
        });
    }
    state.thread_folders.push(ThreadFolder {
        id: "work".into(),
        name: "Work".into(),
        threads: vec![],
    });
    (ui, state)
}

fn frame(ui: &mut Ui, state: &mut AppState, input: &Input) -> Vec<UserAction> {
    let actions = ui.frame(input, |f| build(state, f, input));
    let snap = ui.snapshot().unwrap();
    ui.activate(&snap).unwrap();
    assert_eq!(ui.stats().duplicate_count, 0);
    assert!(ui.stats().overflow.is_empty(), "{:?}", ui.stats().overflow);
    actions
}

fn bounds(ui: &mut Ui, label: &str) -> Option<Rect> {
    ui.snapshot()
        .unwrap()
        .accessibility_nodes()
        .into_iter()
        .filter(|n| n.name.as_deref() == Some(label))
        .max_by(|a, b| a.bounds.w.total_cmp(&b.bounds.w))
        .map(|n| n.bounds)
}

fn drag(ui: &mut Ui, state: &mut AppState, to: &str, cancel: bool) -> Vec<UserAction> {
    assert!(frame(ui, state, &input()).is_empty());
    let src = bounds(ui, "Notes").unwrap();
    let dst = bounds(ui, to).unwrap();
    let mut press = input();
    press
        .set_cursor(src.x + src.w * 0.5, src.y + src.h * 0.5)
        .set_mouse_down(MouseButton::Left, true)
        .set_mouse_pressed(MouseButton::Left, true);
    assert!(frame(ui, state, &press).is_empty());
    let mut motion = input();
    motion
        .set_cursor(dst.x + dst.w * 0.5, dst.y + dst.h * 0.5)
        .set_mouse_down(MouseButton::Left, true);
    assert!(frame(ui, state, &motion).is_empty());
    assert!(bounds(ui, "Move to top level").is_some());
    if cancel {
        motion.push_key(key::ESCAPE, true, false);
        assert!(frame(ui, state, &motion).is_empty());
    }
    let mut release = input();
    release
        .set_cursor(dst.x + dst.w * 0.5, dst.y + dst.h * 0.5)
        .set_mouse_released(MouseButton::Left, true);
    frame(ui, state, &release)
}

#[test]
fn drag_to_collapsed_folder_and_back_without_selecting() {
    let (mut ui, mut state) = workbench();
    assert!(click_named(&mut ui, &mut state, "Work").is_empty());
    assert!(state.collapsed_folders.contains("work"));
    assert!(drag(&mut ui, &mut state, "Work", true).is_empty());
    assert!(drag(&mut ui, &mut state, "Ideas", false).is_empty());
    for (to, folder_id) in [("Work", Some("work")), ("Threads", None)] {
        let moves = drag(&mut ui, &mut state, to, false);
        assert_eq!(
            moves,
            [UserAction::MoveToFolder {
                thread_id: "a".into(),
                folder_id: folder_id.map(str::to_owned),
            }]
        );
        apply_action(&mut state, moves.into_iter().next().unwrap());
        assert!(state.session.thread_id.is_none());
        assert!(state.collapsed_folders.is_empty());
        assert_eq!(
            state.thread_folders[0].threads.len(),
            usize::from(folder_id.is_some())
        );
    }
    assert_eq!(
        click_named(&mut ui, &mut state, "Notes"),
        [UserAction::SelectThread("a".into())]
    );
}

#[test]
fn create_validate_rename_and_remove_folder_from_sidebar() {
    let (mut ui, mut state) = workbench();
    assert!(click_named(&mut ui, &mut state, "New folder").is_empty());
    assert!(frame(&mut ui, &mut state, input().set_text("work")).is_empty());
    assert!(
        frame(
            &mut ui,
            &mut state,
            input().push_key(key::RETURN, true, false)
        )
        .is_empty()
    );
    assert!(bounds(&mut ui, "A folder with this name already exists.").is_some());
    assert!(
        frame(
            &mut ui,
            &mut state,
            input().push_key(key::ESCAPE, true, false)
        )
        .is_empty()
    );
    assert!(click_named(&mut ui, &mut state, "New folder").is_empty());
    assert!(frame(&mut ui, &mut state, input().set_text("Drafts")).is_empty());
    assert_eq!(
        frame(
            &mut ui,
            &mut state,
            input().push_key(key::RETURN, true, false)
        ),
        [UserAction::CreateFolder("Drafts".into())]
    );
    assert!(click_named(&mut ui, &mut state, "Folder options for Work").is_empty());
    assert!(click_named(&mut ui, &mut state, "Rename folder").is_empty());
    assert!(frame(&mut ui, &mut state, &input()).is_empty());
    assert!(frame(&mut ui, &mut state, input().set_text("Archive")).is_empty());
    assert_eq!(
        click_named(&mut ui, &mut state, "Save folder"),
        [UserAction::RenameFolder {
            id: "work".into(),
            name: "Archive".into()
        }]
    );
    assert!(click_named(&mut ui, &mut state, "Folder options for Work").is_empty());
    assert_eq!(
        click_named(&mut ui, &mut state, "Remove folder"),
        [UserAction::RemoveFolder("work".into())]
    );
}

#[test]
fn thread_menu_moves_without_dragging_and_search_excludes_empty_threads() {
    let (mut ui, mut state) = workbench();
    state.session.thread_id = Some("a".into());
    assert!(frame(&mut ui, &mut state, &input()).is_empty());
    assert!(bounds(&mut ui, "Hidden").is_none());
    assert!(bounds(&mut ui, "internal").is_none_or(|b| b.x > state.sidebar_width));
    assert!(click_named(&mut ui, &mut state, "Options for Notes").is_empty());
    assert!(click_named(&mut ui, &mut state, "Move to folder…").is_empty());
    let moves = click_named(&mut ui, &mut state, "Work");
    assert_eq!(
        moves,
        [UserAction::MoveToFolder {
            thread_id: "a".into(),
            folder_id: Some("work".into())
        }]
    );
    apply_action(&mut state, moves.into_iter().next().unwrap());
    assert!(click_named(&mut ui, &mut state, "Options for Notes").is_empty());
    assert_eq!(
        click_named(&mut ui, &mut state, "Move out of folder"),
        [UserAction::MoveToFolder {
            thread_id: "a".into(),
            folder_id: None
        }]
    );
    state.thread_filter_buf.set("Hidden");
    assert!(frame(&mut ui, &mut state, &input()).is_empty());
    assert!(bounds(&mut ui, "No matches").is_some());
}

#[test]
fn pinned_threads_appear_once_and_empty_folders_fit_the_compact_sidebar() {
    use optics_app::ui::A11yRole;
    let (mut ui, mut state) = workbench();
    state.sidebar_width = crate::ui::layout::SIDEBAR_MIN;
    state.text_scale = 1.25;
    state.pinned_threads = vec!["a".into(), "c".into()];
    state.thread_folders[0].threads = vec!["a".into(), "c".into()];
    state.thread_folders[0].name = "Long folder name ".repeat(4);
    state.threads[1].title = "Long thread name ".repeat(10);
    let small = Input::new((760., 520.), 1. / 60.);
    assert!(frame(&mut ui, &mut state, &small).is_empty());
    let nodes = ui.snapshot().unwrap().accessibility_nodes();
    for label in [
        "Notes",
        &state.thread_folders[0].name,
        &state.threads[1].title,
        "New folder",
    ] {
        let mut rows = nodes
            .iter()
            .filter(|n| n.role == A11yRole::Button && n.name.as_deref() == Some(label));
        let row = rows.next().expect(label);
        assert!(row.bounds.x + row.bounds.w <= state.sidebar_width);
        assert!(rows.next().is_none(), "duplicate {label}");
    }
    assert!(bounds(&mut ui, "Pinned").is_some());
    assert!(bounds(&mut ui, "Hidden").is_none());
    assert!(click_named(&mut ui, &mut state, "New folder").is_empty());
    assert!(frame(&mut ui, &mut state, &small).is_empty());
    assert!(bounds(&mut ui, "folder_name").is_some());
}

#[test]
fn navigation_tooltips_are_accessible_without_hover() {
    let (mut ui, mut state) = workbench();
    frame(&mut ui, &mut state, &input());
    let nodes = ui.snapshot().unwrap().accessibility_nodes();
    assert!(nodes.iter().any(|node| {
        node.name.as_deref() == Some("Marketplace")
            && node.description.as_deref() == Some("Marketplace (Ctrl+Shift+X)")
    }));
}
