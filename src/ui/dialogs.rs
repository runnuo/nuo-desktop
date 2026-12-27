//! Native file dialogs return file URIs for both open and save operations.
use optics_app::ui::patterns::{ToastLevel, ToastQueue};
use optics_app::window::{FileDialog, PickError, file_uri_to_path};

pub(super) fn choose_workspace(toasts: &mut ToastQueue) -> Option<String> {
    let picker = FileDialog::new()
        .title("Choose workspace")
        .directory_only(true);
    local_path(picker.pick_path(), toasts)
}

pub(super) fn local_path(
    result: Result<String, PickError>,
    toasts: &mut ToastQueue,
) -> Option<String> {
    match result {
        Ok(uri) => {
            if let Some(path) = file_uri_to_path(&uri) {
                return Some(path);
            }
            toasts.push("Choose a local path", ToastLevel::Error, 0.);
        }
        Err(PickError::Cancelled) => {}
        Err(error) => toasts.push(&error.to_string(), ToastLevel::Error, 0.),
    }
    None
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn picker_cancellation_is_silent_and_failed_selections_are_reported() {
        let mut toasts = ToastQueue::new();
        assert_eq!(local_path(Err(PickError::Cancelled), &mut toasts), None);
        assert!(toasts.is_empty());
        for error in [
            PickError::Unavailable,
            PickError::Truncated,
            PickError::InvalidUtf8,
        ] {
            assert_eq!(local_path(Err(error), &mut toasts), None);
        }
        assert_eq!(
            local_path(Ok("file://remote/share".into()), &mut toasts),
            None
        );
        assert_eq!(toasts.len(), 4);
    }

    #[test]
    fn selected_paths_are_decoded_exactly_once_before_export() {
        let mut toasts = ToastQueue::new();
        let path = local_path(Ok("file:///tmp/notes%20%2520.md".into()), &mut toasts);
        assert_eq!(path.as_deref(), Some("/tmp/notes %20.md"));
        assert!(toasts.is_empty());
    }
}
