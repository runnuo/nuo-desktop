//! Persistent desktop configuration (saved remote server profiles, appearance,
//! layout, pinned threads, folders, and open tabs).

use std::path::PathBuf;

use serde::{Deserialize, Serialize};

use crate::state::settings::{
    AccentChoice, INSPECTOR_MAX, INSPECTOR_MIN, SIDEBAR_MAX, SIDEBAR_MIN, ThemeMode,
    default_inspector_width, default_sidebar_width, default_text_scale,
};

fn default_true() -> bool {
    true
}

/// One saved remote Nuo server connection profile.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct RemoteProfile {
    pub name: String,
    pub url: String,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub token: Option<String>,
}

/// Local sidebar organization. Thread IDs keep their original workspace bindings.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct ThreadFolder {
    pub id: String,
    pub name: String,
    #[serde(default)]
    pub threads: Vec<String>,
}

/// Persisted `desktop.json` configuration stored under `nuo-desktop`'s XDG config dir.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
#[serde(default)]
pub struct DesktopConfig {
    pub managed: bool,
    #[serde(default)]
    pub profiles: Vec<RemoteProfile>,
    #[serde(default)]
    pub theme_mode: ThemeMode,
    #[serde(default)]
    pub accent: AccentChoice,
    #[serde(default)]
    pub reduced_motion: bool,
    #[serde(default = "default_text_scale")]
    pub text_scale: f32,
    #[serde(default = "default_true")]
    pub sidebar_open: bool,
    #[serde(default = "default_sidebar_width")]
    pub sidebar_width: f32,
    #[serde(default)]
    pub inspector_open: bool,
    #[serde(default = "default_inspector_width")]
    pub inspector_width: f32,
    #[serde(default)]
    pub pinned_threads: Vec<String>,
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub thread_folders: Vec<ThreadFolder>,
    #[serde(default)]
    pub open_tabs: Vec<String>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub active_thread: Option<String>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub default_role: Option<String>,
    pub conversations: std::collections::BTreeMap<String, crate::state::conversation::Choices>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub workspace_path: Option<String>,
}

impl Default for DesktopConfig {
    fn default() -> Self {
        Self {
            managed: false,
            profiles: Vec::new(),
            theme_mode: ThemeMode::System,
            accent: AccentChoice::Blue,
            reduced_motion: false,
            text_scale: default_text_scale(),
            sidebar_open: true,
            sidebar_width: default_sidebar_width(),
            inspector_open: false,
            inspector_width: default_inspector_width(),
            pinned_threads: Vec::new(),
            thread_folders: Vec::new(),
            open_tabs: Vec::new(),
            active_thread: None,
            default_role: None,
            conversations: Default::default(),
            workspace_path: None,
        }
    }
}

impl DesktopConfig {
    pub fn config_path() -> PathBuf {
        crate::platform::paths::config_file()
    }

    pub fn load() -> Self {
        let path = Self::config_path();
        let Ok(bytes) = std::fs::read(&path) else {
            return Self::default();
        };
        serde_json::from_slice(&bytes).unwrap_or_default()
    }

    pub fn save(&self) -> Result<(), String> {
        let path = Self::config_path();
        nuo_host::fsutil::atomic_write_json(&path, self)
            .map_err(|err| format!("failed to save {}: {err}", path.display()))
    }

    /// Normalize folder membership and clamp layout values from hand-edited files.
    pub fn sanitized(mut self) -> Self {
        crate::state::folders::sanitize(&mut self.thread_folders);
        self.sidebar_width = self.sidebar_width.clamp(SIDEBAR_MIN, SIDEBAR_MAX);
        self.inspector_width = self.inspector_width.clamp(INSPECTOR_MIN, INSPECTOR_MAX);
        self.text_scale = if self.text_scale.is_finite() {
            self.text_scale.clamp(0.85, 1.5)
        } else {
            1.0
        };
        self
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn desktop_config_round_trips_profiles() {
        let tmp = tempfile::tempdir().expect("tempdir");
        let _guard = crate::platform::paths::TestDesktopPathsGuard::install(tmp.path());

        let cfg = DesktopConfig {
            profiles: vec![RemoteProfile {
                name: "Lab".to_string(),
                url: "wss://lab.example:9800".to_string(),
                token: Some("secret".to_string()),
            }],
            theme_mode: ThemeMode::Dark,
            accent: AccentChoice::Emerald,
            sidebar_width: 300.0,
            pinned_threads: vec!["t-1".to_string()],
            thread_folders: vec![ThreadFolder {
                id: "work".into(),
                name: "Work".into(),
                threads: vec!["t-2".into(), "t-3".into()],
            }],
            open_tabs: vec!["t-1".to_string()],
            active_thread: Some("t-1".to_string()),
            ..DesktopConfig::default()
        };
        cfg.save().expect("save succeeds");
        let loaded = DesktopConfig::load();
        assert_eq!(loaded, cfg);
    }

    #[test]
    fn older_desktop_config_starts_without_folders() {
        let cfg: DesktopConfig = serde_json::from_str(r#"{"pinned_threads":["t-1"]}"#).unwrap();
        assert_eq!(cfg.pinned_threads, ["t-1"]);
        assert!(cfg.thread_folders.is_empty());
    }

    #[test]
    fn folder_restore_keeps_the_first_membership_even_before_threads_load() {
        let cfg = serde_json::from_str::<DesktopConfig>(
            r#"{"thread_folders":[
                {"id":"a","name":" Work ","threads":["one","one"]},
                {"id":"b","name":"Notes","threads":["one","two",""]},
                {"id":"a","name":"Duplicate ID"},
                {"id":"c","name":"work"},
                {"id":"d","name":" "}
            ]}"#,
        )
        .unwrap()
        .sanitized();
        assert_eq!(cfg.thread_folders.len(), 2);
        assert_eq!(cfg.thread_folders[0].name, "Work");
        assert_eq!(cfg.thread_folders[0].threads, ["one"]);
        assert_eq!(cfg.thread_folders[1].threads, ["two"]);
    }

    #[test]
    fn desktop_config_sanitizes_layout_bounds() {
        let cfg = DesktopConfig {
            sidebar_width: 5.0,
            inspector_width: 9_000.0,
            text_scale: f32::NAN,
            ..DesktopConfig::default()
        }
        .sanitized();
        assert_eq!(cfg.sidebar_width, 180.0);
        assert_eq!(cfg.inspector_width, 420.0);
        assert_eq!(cfg.text_scale, 1.0);
    }
}
