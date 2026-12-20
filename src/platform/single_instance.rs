//! Desktop application single-instance lock (`desktop.lock`).
//!
//! Prevents accidentally launching multiple desktop windows against the same
//! `NUO_HOME` instance directory.

use nuo_host::lock::ProcessLock;

/// RAII guard proving this process is the sole `nuo-desktop` instance for the
/// active `NUO_HOME`.
pub struct DesktopInstanceLock {
    _lock: ProcessLock,
}

impl DesktopInstanceLock {
    /// Attempt to acquire `nuo-desktop`'s own single-instance lock.
    pub fn acquire() -> Result<Self, String> {
        let lock_path = crate::platform::paths::instance_lock_file();
        match ProcessLock::acquire(&lock_path) {
            Ok(lock) => Ok(Self { _lock: lock }),
            Err(_) => {
                let holder = ProcessLock::probe_holder(&lock_path)
                    .map(|pid| format!(" (pid {pid})"))
                    .unwrap_or_default();
                Err(format!(
                    "nuo-desktop is already running{holder}; use --sandbox-dir <dir> to launch an isolated instance"
                ))
            }
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn desktop_instance_lock_prevents_second_acquire_until_dropped() {
        let tmp = tempfile::tempdir().expect("tempdir");
        let _guard = crate::platform::paths::TestDesktopPathsGuard::install(tmp.path());

        let first = DesktopInstanceLock::acquire().expect("first acquire succeeds");
        assert!(DesktopInstanceLock::acquire().is_err());
        drop(first);
        let _second = DesktopInstanceLock::acquire().expect("re-acquire after drop succeeds");
    }
}
