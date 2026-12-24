#![allow(clippy::unwrap_used, clippy::expect_used, clippy::panic)]
use nuo_host::lock::ProcessLock;
use std::process::Command;

#[test]
fn another_instance_in_the_same_sandbox_is_refused_before_ui_startup() {
    let home = tempfile::tempdir().unwrap();
    let lock = home.path().join("runtime/desktop.lock");
    let _existing = ProcessLock::acquire(&lock).unwrap();
    let output = Command::new(env!("CARGO_BIN_EXE_nuo-desktop"))
        .env_clear()
        .env("HOME", home.path())
        .arg("--sandbox-dir")
        .arg(home.path())
        .output()
        .unwrap();
    assert!(!output.status.success());
    let stderr = String::from_utf8_lossy(&output.stderr);
    assert!(
        stderr.contains("nuo-desktop is already running"),
        "{stderr}"
    );
    assert!(!home.path().join("config/nuo-desktop/desktop.json").exists());
}
