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

#[test]
fn headless_data_commands_use_only_the_selected_sandbox() {
    let home = tempfile::tempdir().unwrap();
    let other = tempfile::tempdir().unwrap();
    let run = |root: &std::path::Path, args: &[&str]| {
        let output = Command::new(env!("CARGO_BIN_EXE_nuo-desktop"))
            .current_dir(home.path())
            .env("NUO_HOME", home.path())
            .arg("--sandbox-dir")
            .arg(root)
            .args(["--standalone", "data"])
            .args(args)
            .output()
            .unwrap();
        assert!(
            output.status.success(),
            "{}",
            String::from_utf8_lossy(&output.stderr)
        );
        serde_json::from_slice::<serde_json::Value>(&output.stdout).unwrap()
    };
    std::fs::write(home.path().join("numbers"), "2\n-4").unwrap();
    let upload = run(home.path(), &["upload", "numbers", "text/plain", "120"]);
    assert_eq!(run(home.path(), &["artifacts"])[0], upload);
    assert_eq!(run(other.path(), &["artifacts"]), serde_json::json!([]));
    let id = upload["id"].as_str().unwrap();
    assert_eq!(
        run(home.path(), &["analyze", id])["integer_column"]["sum"],
        "-2"
    );
    assert_eq!(run(home.path(), &["download", id, "copy"]), upload);
    assert_eq!(std::fs::read(home.path().join("copy")).unwrap(), b"2\n-4");
}
