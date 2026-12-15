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
