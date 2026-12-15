use std::{fs, path::Path, process::Command};

fn check(dir: &Path) -> Command {
    let mut cmd = Command::new(env!("CARGO_BIN_EXE_ktk-schedule"));
    cmd.current_dir(dir)
        .env_clear()
        .env("BOT_TOKEN", "123456:TEST")
        .env("CREDENTIALS_SECRET", "a".repeat(32))
        .env("DATABASE_PATH", "test.sqlite3")
        .arg("--check");
    cmd
}

#[test]
fn rejects_malformed_settings_before_opening_sqlite() {
    let dir = tempfile::tempdir().unwrap();
    for (input, message) in [
        ("BOT_TOKEN='private-value", "invalid .env syntax"),
        ("RUST_LOG=private-value=invalid", "invalid RUST_LOG"),
    ] {
        fs::write(dir.path().join(".env"), input).unwrap();
        let output = check(dir.path()).output().unwrap();
        assert!(!output.status.success());
        let error = String::from_utf8_lossy(&output.stderr);
        assert!(error.contains(message), "{error}");
        assert!(!error.contains("private-value"));
        assert!(!dir.path().join("test.sqlite3").exists());
    }
}

#[test]
fn unreadable_credential_does_not_fall_back_to_environment() {
    let dir = tempfile::tempdir().unwrap();
    fs::write(dir.path().join(".env"), "").unwrap();
    fs::create_dir(dir.path().join("bot_token")).unwrap();
    let output = check(dir.path())
        .env("CREDENTIALS_DIRECTORY", dir.path())
        .output()
        .unwrap();
    assert!(!output.status.success());
    assert!(String::from_utf8_lossy(&output.stderr).contains("systemd credential BOT_TOKEN"));
    assert!(check(dir.path()).output().unwrap().status.success());
}
