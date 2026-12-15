//! `sweeploom vault approve` as an agent would run it: no terminal, the passphrase in the
//! environment. It must refuse before it reads a passphrase or talks to anything.

use std::process::{Command, Output, Stdio};

fn run(args: &[&str], envs: &[(&str, &str)]) -> Output {
    let mut command = Command::new(env!("CARGO_BIN_EXE_sweeploom"));
    command
        .args(args)
        .stdin(Stdio::null())
        .stdout(Stdio::piped())
        .stderr(Stdio::piped());
    for (key, value) in envs {
        command.env(key, value);
    }
    command.output().unwrap()
}

#[test]
fn approve_without_a_terminal_fails() {
    let out = run(&["vault", "approve", "0123456789abcdef"], &[]);
    assert!(!out.status.success());
    let text = String::from_utf8_lossy(&out.stderr);
    assert!(text.contains("terminal"), "{text}");
    assert!(String::from_utf8_lossy(&out.stdout).is_empty());
}

#[test]
fn the_passphrase_variable_does_not_replace_the_terminal() {
    let out = run(
        &["vault", "approve", "0123456789abcdef"],
        &[
            ("SWEEPLOOM_VAULT_PASSPHRASE", "test-pass-ok"),
            ("SWEEPLOOM_VAULT_SECRET", "test-pass-ok"),
        ],
    );
    assert!(!out.status.success());
    let text = String::from_utf8_lossy(&out.stderr);
    assert!(text.contains("terminal"), "{text}");
    assert!(!String::from_utf8_lossy(&out.stdout).contains("approved"));
}

#[test]
fn pending_without_the_app_marks_file_rows_unverified() {
    let dir = std::env::temp_dir().join(format!("sweeploom-pending-cli-{}", std::process::id()));
    let _ = std::fs::remove_dir_all(&dir);
    std::fs::create_dir_all(dir.join("vault-pending")).unwrap();
    std::fs::write(
        dir.join("vault-pending").join("0123456789abcdef.json"),
        r#"{"id":"0123456789abcdef","op":"token","name":"written-by-anyone","detail":"x"}"#,
    )
    .unwrap();
    let out = run(
        &["vault", "pending"],
        &[("SWEEPLOOM_APP_DATA", dir.to_str().unwrap())],
    );
    let _ = std::fs::remove_dir_all(&dir);
    assert!(out.status.success());
    let stdout = String::from_utf8_lossy(&out.stdout);
    // A SweepLoom app of this build may be running and answer instead; then its rows are shown.
    if stdout.contains("unverified") {
        assert!(stdout.contains("any program can write these"), "{stdout}");
        let row = stdout
            .lines()
            .find(|line| line.contains("written-by-anyone"))
            .unwrap();
        assert!(row.ends_with("unverified"), "{row}");
    } else {
        assert!(!stdout.contains("written-by-anyone"), "{stdout}");
    }
}

/// Needs the real app: `cargo build -p sweeploom-gui -p sweeploom`, start
/// `target/<profile>/sweeploom-gui.exe` (it must sit next to this test's `sweeploom.exe`), then
/// run with `--ignored`. The CLI must pass the image and SID check and reach the app.
#[cfg(windows)]
#[test]
#[ignore = "needs the SweepLoom GUI running from the same target directory"]
fn deny_reaches_the_running_app_through_the_checked_pipe() {
    let out = run(&["vault", "deny", "0123456789abcdef"], &[]);
    let text = String::from_utf8_lossy(&out.stderr);
    assert!(!text.contains("GUI not found"), "{text}");
    assert!(text.contains("no pending approval"), "{text}");
}
