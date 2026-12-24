//! Application-owned XDG directory layout for `nuo-desktop`.
//!
//! Keeps `nuo-desktop`'s own configuration (`desktop.json`), state, cache, and
//! runtime lock (`desktop.lock`) strictly under the `nuo-desktop` XDG
//! namespace (`~/.config/nuo-desktop`, `$XDG_RUNTIME_DIR/nuo-desktop`, etc.),
//! completely separate from `nuo-server` and `nuo-cli`.

use std::path::{Path, PathBuf};
use std::sync::OnceLock;

use nuo_host::paths::{DESKTOP_APP_NAME, Dirs, PathsOverride};

static DESKTOP_DIRS: OnceLock<Dirs> = OnceLock::new();

#[cfg(test)]
static TEST_DESKTOP_DIRS: std::sync::RwLock<Option<Dirs>> = std::sync::RwLock::new(None);
#[cfg(test)]
static TEST_DESKTOP_GUARD: std::sync::Mutex<()> = std::sync::Mutex::new(());

/// Install a process-wide `--sandbox-dir` override for `nuo-desktop`'s own
/// XDG directories. Must be called once at startup before reading paths.
pub fn install_sandbox(root: &Path) {
    let absolute = std::path::absolute(root);
    let root = absolute.as_deref().unwrap_or(root);
    let overrides = PathsOverride {
        config_dir: Some(root.join("config")),
        data_dir: Some(root.join("data")),
        state_dir: Some(root.join("state")),
        cache_dir: Some(root.join("cache")),
    };
    let mut dirs = Dirs::resolve_for_app(DESKTOP_APP_NAME, &overrides);
    dirs.runtime_dir = Some(root.join("runtime"));
    let _ = DESKTOP_DIRS.set(dirs);
}

/// Resolve `nuo-desktop`'s own XDG directories.
pub fn get() -> Dirs {
    #[cfg(test)]
    if let Some(dirs) = TEST_DESKTOP_DIRS
        .read()
        .unwrap_or_else(|e| e.into_inner())
        .clone()
    {
        return dirs;
    }
    if let Some(dirs) = DESKTOP_DIRS.get() {
        return dirs.clone();
    }
    nuo_host::paths::for_app(DESKTOP_APP_NAME)
}

/// Path to `nuo-desktop`'s own persisted configuration (`desktop.json`).
pub fn config_file() -> PathBuf {
    get().config_dir.join("desktop.json")
}

/// Directory for `nuo-desktop`'s own local monolithic thread files (`threads/`).
pub fn threads_dir() -> PathBuf {
    get().data_dir.join("threads")
}

/// Path to `nuo-desktop`'s own single-instance lock (`desktop.lock`).
pub fn instance_lock_file() -> PathBuf {
    get().instance_dir().join("desktop.lock")
}

#[cfg(test)]
pub struct TestDesktopPathsGuard {
    _guard: std::sync::MutexGuard<'static, ()>,
}

#[cfg(test)]
impl TestDesktopPathsGuard {
    pub fn install(root: &Path) -> Self {
        let guard = TEST_DESKTOP_GUARD.lock().unwrap_or_else(|e| e.into_inner());
        let dirs = Dirs {
            config_dir: root.join("config"),
            data_dir: root.join("data"),
            state_dir: root.join("state"),
            cache_dir: root.join("cache"),
            runtime_dir: Some(root.join("runtime")),
        };
        *TEST_DESKTOP_DIRS.write().unwrap_or_else(|e| e.into_inner()) = Some(dirs);
        Self { _guard: guard }
    }
}

#[cfg(test)]
impl Drop for TestDesktopPathsGuard {
    fn drop(&mut self) {
        *TEST_DESKTOP_DIRS.write().unwrap_or_else(|e| e.into_inner()) = None;
    }
}
