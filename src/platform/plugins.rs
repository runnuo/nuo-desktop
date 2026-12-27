//! Desktop-only, declarative plugin discovery. The registry outlives
//! connections and threads. No manifest field is a command, URL or code path.

use std::fs;
use std::io;
use std::path::Path;

use serde::Deserialize;

/// Local extension API supported by this client.
pub const EXTENSION_HOST: nuo_host::extensions::Host = nuo_host::extensions::Host {
    name: "desktop",
    api: 1,
    renderer: "link_cards",
};

const MAX_MANIFEST_BYTES: usize = 64 * 1024;

#[derive(Clone, Copy, Debug, Default, Deserialize, PartialEq, Eq)]
#[serde(rename_all = "snake_case")]
pub enum Tabs {
    #[default]
    Selectable,
    Stacked,
}

#[derive(Clone, Copy, Debug, Default, Deserialize, PartialEq, Eq)]
#[serde(rename_all = "snake_case")]
pub enum Diff {
    #[default]
    Unified,
    Split,
}

#[derive(Clone, Copy, Debug, Default, Deserialize, PartialEq, Eq)]
#[serde(rename_all = "snake_case")]
pub enum ListIntent {
    #[default]
    Copy,
    Inline,
}

// Omission leaves the slot unclaimed. An explicit null is malformed.
fn slot<'de, D, T>(d: D) -> Result<Option<T>, D::Error>
where
    D: serde::Deserializer<'de>,
    T: Deserialize<'de>,
{
    T::deserialize(d).map(Some)
}

#[derive(Debug, Default, Deserialize)]
#[serde(deny_unknown_fields)]
struct Renderers {
    #[serde(default, deserialize_with = "slot")]
    tabs: Option<Tabs>,
    #[serde(default, deserialize_with = "slot")]
    diff: Option<Diff>,
}

#[derive(Debug, Default, Deserialize)]
#[serde(deny_unknown_fields)]
struct Behavior {
    #[serde(default, deserialize_with = "slot")]
    list_intent: Option<ListIntent>,
}

#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
struct Manifest {
    schema_version: u32,
    host: String,
    id: String,
    #[serde(default, deserialize_with = "slot")]
    enabled: Option<bool>,
    #[serde(default)]
    renderers: Renderers,
    #[serde(default)]
    behavior: Behavior,
}

/// Only explicit user choices can reach the local extension installer.
#[derive(Clone, Debug, PartialEq)]
pub enum DesktopPluginChange {
    Reload,
    InstallRenderer(String),
    InstallDisplay(String),
}

impl DesktopPluginChange {
    pub fn apply(self) -> io::Result<DesktopPlugins> {
        match self {
            Self::Reload => {}
            Self::InstallRenderer(path) => nuo_host::extensions::manage(
                &super::paths::get().config_dir.join("extensions"),
                EXTENSION_HOST,
                &["install".into(), path],
            )?,
            Self::InstallDisplay(path) => DesktopPlugins::install_display(Path::new(&path))?,
        }
        Ok(DesktopPlugins::load())
    }
}

/// Slots are populated only by complete, conflict-free manifests.
#[derive(Debug, Default)]
pub struct DesktopPlugins {
    pub extensions: nuo_host::extensions::Registry,
    renderers: Renderers,
    behavior: Behavior,
    pub active: Vec<String>,
    pub disabled: Vec<String>,
    pub diagnostics: Vec<String>,
}

impl DesktopPlugins {
    pub fn tabs(&self) -> Tabs {
        self.renderers.tabs.unwrap_or_default()
    }

    pub fn diff(&self) -> Diff {
        self.renderers.diff.unwrap_or_default()
    }

    pub fn list_intent(&self) -> ListIntent {
        self.behavior.list_intent.unwrap_or_default()
    }

    pub fn load() -> Self {
        let dir = super::paths::get().config_dir;
        let mut plugins = Self::load_from(&dir.join("plugins"));
        plugins.extensions = nuo_host::extensions::Registry::load(
            &dir.join("extensions"),
            crate::platform::plugins::EXTENSION_HOST,
        );
        plugins
    }

    pub(crate) fn load_from(dir: &Path) -> Self {
        let mut registry = Self::default();
        if let Err(err) = registry.discover(dir) {
            registry.diagnostics.push(format!("{dir:?} — {err}"));
        }
        registry
    }

    fn discover(&mut self, dir: &Path) -> io::Result<()> {
        if !dir.is_absolute() {
            return Err(io::Error::other("expected an absolute path"));
        }
        match dir.symlink_metadata() {
            Err(err) if err.kind() == io::ErrorKind::NotFound => return Ok(()),
            Ok(meta) if !meta.is_dir() => return Err(io::Error::other("expected a directory")),
            result => result?,
        };
        let mut paths = Vec::new();
        for entry in fs::read_dir(dir)? {
            match entry {
                Ok(entry) if entry.path().extension().is_some_and(|ext| ext == "json") => {
                    paths.push(entry.path());
                }
                Ok(_) => {}
                Err(err) => self.diagnostics.push(err.to_string()),
            }
        }
        paths.sort_unstable();
        for path in paths {
            if let Err(err) = self.register(&path) {
                let name = path.file_name().unwrap_or_default();
                self.diagnostics.push(format!("{name:?} — {err}"));
            }
        }
        Ok(())
    }

    fn install_display(source: &Path) -> io::Result<()> {
        use std::io::Write;
        if source.extension().is_none_or(|ext| ext != "json") {
            return Err(io::Error::other("choose a display plugin named <id>.json"));
        }
        let config = super::paths::get().config_dir;
        if config
            .symlink_metadata()
            .is_ok_and(|meta| meta.is_symlink())
        {
            return Err(io::Error::other("expected a local configuration directory"));
        }
        let dir = config.join("plugins");
        // Register the candidate last, even if its filename sorts first.
        // An install must never displace an existing renderer or behavior.
        let mut current = Self::default();
        current.discover(&dir)?;
        let bytes = current.register(source)?;
        let name = source
            .file_name()
            .ok_or_else(|| io::Error::other("missing plugin filename"))?;
        let destination = dir.join(name);
        if !dir.try_exists()? {
            nuo_host::secure_file::create_private_parent(&destination)?;
        }
        if !dir.symlink_metadata()?.is_dir() {
            return Err(io::Error::other("expected a local plugin directory"));
        }
        let mut file = nuo_host::secure_file::create_new_private_file(&destination)?;
        if let Err(err) = file.write_all(&bytes).and_then(|()| file.sync_all()) {
            drop(file);
            let _ = fs::remove_file(&destination);
            return Err(err);
        }
        Ok(())
    }

    // Return the exact validated bytes so installation never reopens the source.
    fn register(&mut self, path: &Path) -> io::Result<Vec<u8>> {
        let meta = path.symlink_metadata()?;
        if !meta.is_file() || meta.len() > MAX_MANIFEST_BYTES as u64 {
            return Err(io::Error::other(
                "expected a regular file of at most 64 KiB",
            ));
        }
        let bytes = nuo_host::secure_file::read_private(path)?;
        if bytes.len() > MAX_MANIFEST_BYTES {
            return Err(io::Error::other("manifest exceeds 64 KiB"));
        }
        let manifest: Manifest = serde_json::from_slice(&bytes).map_err(|error| {
            io::Error::other(format!(
                "invalid manifest at line {}, column {}",
                error.line(),
                error.column()
            ))
        })?;
        if manifest.schema_version != 1 || manifest.host != "desktop" {
            return Err(io::Error::other("expected desktop schema version 1"));
        }
        let id = &manifest.id;
        if id.len() > 64
            || !id.as_bytes().first().is_some_and(u8::is_ascii_lowercase)
            || !id
                .bytes()
                .all(|b| b.is_ascii_lowercase() || b.is_ascii_digit() || b == b'-')
            || path.file_stem() != Some(id.as_ref())
        {
            return Err(io::Error::other("invalid id or filename mismatch"));
        }
        if manifest.enabled == Some(false) {
            self.disabled.push(manifest.id);
            return Ok(bytes);
        }
        let Renderers { tabs, diff } = manifest.renderers;
        let Behavior { list_intent } = manifest.behavior;
        if tabs.is_none() && diff.is_none() && list_intent.is_none() {
            return Err(io::Error::other("no renderer or behavior declared"));
        }
        for (key, claimed) in [
            (
                "renderers.tabs",
                tabs.is_some() && self.renderers.tabs.is_some(),
            ),
            (
                "renderers.diff",
                diff.is_some() && self.renderers.diff.is_some(),
            ),
            (
                "behavior.list_intent",
                list_intent.is_some() && self.behavior.list_intent.is_some(),
            ),
        ] {
            if claimed {
                return Err(io::Error::other(format!(
                    "{key} already in use by an earlier plugin"
                )));
            }
        }
        self.renderers.tabs = self.renderers.tabs.or(tabs);
        self.renderers.diff = self.renderers.diff.or(diff);
        self.behavior.list_intent = self.behavior.list_intent.or(list_intent);
        self.active.push(manifest.id);
        Ok(bytes)
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    const EXAMPLE: &str = include_str!("../../examples/plugins/review.json");

    #[test]
    fn desktop_plugins_are_scoped_to_startup_and_desktop_config() {
        let root = tempfile::tempdir().unwrap();
        let _guard = crate::platform::paths::TestDesktopPathsGuard::install(root.path());
        let dir = super::super::paths::get().config_dir.join("plugins");
        assert!(DesktopPlugins::load().diagnostics.is_empty());
        fs::create_dir_all(&dir).unwrap();
        let path = dir.join("review.json");
        fs::write(&path, EXAMPLE).unwrap();
        let registry = DesktopPlugins::load();
        assert_eq!(registry.active, ["review"]);
        assert!(registry.diagnostics.is_empty());
        fs::remove_file(path).unwrap();
        assert_eq!(registry.tabs(), Tabs::Stacked);
        assert_eq!(registry.diff(), Diff::Split);
        assert_eq!(registry.list_intent(), ListIntent::Inline);
        let defaults = DesktopPlugins::load();
        assert_eq!(defaults.tabs(), Tabs::Selectable);
        assert_eq!(defaults.diff(), Diff::Unified);
        assert_eq!(defaults.list_intent(), ListIntent::Copy);
    }

    #[test]
    fn display_install_reloads_review_and_preserves_existing_files_and_claims() {
        let root = tempfile::tempdir().unwrap();
        let _guard = crate::platform::paths::TestDesktopPathsGuard::install(root.path());
        let dir = root.path().join("config/plugins");
        let install = |name: &str, contents: &str| {
            let source = root.path().join(name);
            fs::write(&source, contents).unwrap();
            DesktopPluginChange::InstallDisplay(source.display().to_string()).apply()
        };
        assert!(install("wrong.json", EXAMPLE).is_err());
        assert!(install("review.json", &EXAMPLE.replace("desktop", "cli")).is_err());
        let registry = install("review.json", EXAMPLE).unwrap();
        assert_eq!(registry.active, ["review"]);
        assert_eq!(registry.diff(), Diff::Split);
        assert_eq!(registry.tabs(), Tabs::Stacked);
        assert_eq!(registry.list_intent(), ListIntent::Inline);
        assert!(install("aa.json", &EXAMPLE.replace("review", "aa")).is_err());
        assert!(!dir.join("aa.json").exists());
        let disabled = r#"{"schema_version":1,"host":"desktop","id":"review","enabled":false}"#;
        assert!(install("review.json", disabled).is_err());
        assert_eq!(
            fs::read_to_string(dir.join("review.json")).unwrap(),
            EXAMPLE
        );
    }

    #[cfg(unix)]
    #[test]
    fn display_install_rejects_symlinks_at_source_directory_and_destination() {
        use std::os::unix::fs::symlink;
        let root = tempfile::tempdir().unwrap();
        let _guard = crate::platform::paths::TestDesktopPathsGuard::install(root.path());
        let source = root.path().join("review.json");
        let dir = root.path().join("config/plugins");
        let external = root.path().join("outside");
        fs::create_dir(&external).unwrap();
        fs::create_dir(root.path().join("config")).unwrap();
        fs::write(&source, EXAMPLE).unwrap();
        symlink(&external, &dir).unwrap();
        assert!(DesktopPlugins::install_display(&source).is_err());
        assert!(!external.join("review.json").exists());
        fs::remove_file(&dir).unwrap();
        fs::create_dir(&dir).unwrap();
        let alias = external.join("review.json");
        symlink(&source, &alias).unwrap();
        assert!(DesktopPlugins::install_display(&alias).is_err());
        symlink(external.join("absent"), dir.join("review.json")).unwrap();
        assert!(DesktopPlugins::install_display(&source).is_err());
        assert!(!external.join("absent").exists());
    }

    #[test]
    fn renderer_install_is_local_reloaded_and_never_replaces_an_existing_id() {
        let root = tempfile::tempdir().unwrap();
        let _guard = crate::platform::paths::TestDesktopPathsGuard::install(root.path());
        let src = root.path().join("source.json");
        let manifest = r#"{"schema_version":1,"host":"desktop","host_api":1,"id":"links","version":1,"contract":"web.search@1","renderer":"link_cards"}"#;
        let install = || DesktopPluginChange::InstallRenderer(src.display().to_string()).apply();
        fs::write(&src, manifest.replace("desktop", "cli")).unwrap();
        assert!(install().is_err());
        fs::write(&src, manifest).unwrap();
        let plugins = install().unwrap();
        assert!(plugins.extensions.active().contains("web.search@1"));
        assert!(root.path().join("config/extensions/links.json").exists());
        fs::write(&src, manifest.replace("search", "other")).unwrap();
        assert!(install().is_err());
        let plugins = DesktopPluginChange::Reload.apply().unwrap();
        assert!(plugins.extensions.active().contains("web.search@1"));
        assert!(!plugins.extensions.active().contains("web.other@1"));
    }

    #[test]
    fn slots_are_merged_in_filename_order_and_conflicts_are_atomic() {
        let root = tempfile::tempdir().unwrap();
        let dir = root.path();
        let add = |id: &str, fields: &str| {
            fs::write(
                dir.join(format!("{id}.json")),
                format!(r#"{{"schema_version":1,"host":"desktop","id":"{id}",{fields}}}"#),
            )
            .unwrap();
        };
        add("zz", r#""behavior":{"list_intent":"inline"}"#);
        add("bb", r#""renderers":{"tabs":"stacked","diff":"split"}"#);
        add("aa", r#""renderers":{"tabs":"selectable"}"#);
        add("a", r#""enabled":false,"renderers":{"tabs":"stacked"}"#);
        let registry = DesktopPlugins::load_from(dir);
        assert_eq!(registry.active, ["aa", "zz"]);
        assert_eq!(registry.disabled, ["a"]);
        assert_eq!(registry.diagnostics.len(), 1);
        assert!(registry.diagnostics[0].contains("bb.json"));
        assert_eq!(registry.tabs(), Tabs::Selectable);
        assert_eq!(registry.diff(), Diff::Unified);
        assert_eq!(registry.list_intent(), ListIntent::Inline);
    }

    #[test]
    fn malformed_or_foreign_manifests_never_claim_slots() {
        let root = tempfile::tempdir().unwrap();
        let dir = root.path();
        let path = dir.join("review.json");
        for invalid in [
            String::from("invalid"),
            EXAMPLE.replace("desktop", "cli"),
            EXAMPLE.replace("review", "other"),
            EXAMPLE.replace(": 1", ": 2"),
            EXAMPLE.replace("stacked", "other"),
            EXAMPLE.replace("diff", "command"),
            EXAMPLE.replace("behavior", "execute"),
            EXAMPLE.replace("\"split\"", "null"),
            EXAMPLE.replace("\"split\"", "\"split\",\"diff\":\"split\""),
            format!("{EXAMPLE}{}", " ".repeat(MAX_MANIFEST_BYTES)),
        ] {
            fs::write(&path, &invalid).unwrap();
            let registry = DesktopPlugins::load_from(dir);
            assert_eq!(registry.diagnostics.len(), 1);
            assert!(registry.active.is_empty());
            assert_eq!(registry.tabs(), Tabs::Selectable);
        }
        fs::remove_file(path).unwrap();
        for id in ["A", "1", "a_b", &"a".repeat(65)] {
            fs::write(
                dir.join(format!("{id}.json")),
                EXAMPLE.replace("review", id),
            )
            .unwrap();
        }
        fs::create_dir(dir.join("sub.json")).unwrap();
        let registry = DesktopPlugins::load_from(dir);
        assert_eq!(registry.diagnostics.len(), 5);
        assert!(registry.active.is_empty());
    }

    #[cfg(unix)]
    #[test]
    fn group_writable_plugins_and_relative_search_paths_are_rejected() {
        use std::os::unix::fs::PermissionsExt;
        let root = tempfile::tempdir().unwrap();
        let file = root.path().join("review.json");
        fs::write(&file, EXAMPLE).unwrap();
        fs::set_permissions(&file, fs::Permissions::from_mode(0o660)).unwrap();
        for dir in [root.path(), Path::new("plugins")] {
            let registry = DesktopPlugins::load_from(dir);
            assert!(registry.active.is_empty());
            assert_eq!(registry.diagnostics.len(), 1);
        }
    }

    #[cfg(unix)]
    #[test]
    fn neither_directory_nor_manifest_symlinks_are_followed() {
        use std::os::unix::fs::symlink;
        let root = tempfile::tempdir().unwrap();
        let dir = root.path().join("plugins");
        fs::create_dir(&dir).unwrap();
        let path = root.path().join("review.json");
        fs::write(&path, EXAMPLE).unwrap();
        symlink(&path, dir.join("review.json")).unwrap();
        let link = root.path().join("linked");
        symlink(root.path(), &link).unwrap();
        for candidate in [dir, link] {
            let registry = DesktopPlugins::load_from(&candidate);
            assert!(registry.active.is_empty());
            assert_eq!(registry.diagnostics.len(), 1);
        }
    }
}
