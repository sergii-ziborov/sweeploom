use std::cell::Cell;
use std::path::PathBuf;

use super::*;

fn scratch(tag: &str) -> PathBuf {
    let path = std::env::temp_dir().join(format!("sweeploom-consent-{tag}-{}", std::process::id()));
    let _ = std::fs::remove_dir_all(&path);
    std::fs::create_dir_all(&path).unwrap();
    path
}

/// Answers with a fixed result and remembers what it was asked.
struct Fixed {
    answer: fn() -> Result<()>,
    asked: Cell<usize>,
    before: Box<dyn Fn(&Pending)>,
}

impl Fixed {
    fn new(answer: fn() -> Result<()>) -> Self {
        Self {
            answer,
            asked: Cell::new(0),
            before: Box::new(|_| {}),
        }
    }
}

impl ConsentChannel for Fixed {
    fn ask(&self, request: &Pending, _timeout: Duration) -> Result<()> {
        self.asked.set(self.asked.get() + 1);
        (self.before)(request);
        (self.answer)()
    }
}

#[test]
fn only_the_channel_approves_and_the_files_go() {
    let dir = scratch("approve");
    let request = submit(&dir, "token", "openai", "reveal token openai").unwrap();
    assert_eq!(pending(&dir).unwrap(), vec![request.clone()]);
    let channel = Fixed::new(|| Ok(()));
    wait(&dir, &request, &channel, Duration::from_secs(1)).unwrap();
    assert_eq!(channel.asked.get(), 1);
    assert!(pending(&dir).unwrap().is_empty());
    let _ = std::fs::remove_dir_all(dir);
}

#[test]
fn a_hand_written_decision_file_approves_nothing() {
    let dir = scratch("forged");
    let request = submit(&dir, "token", "openai", "reveal token openai").unwrap();
    let mut channel = Fixed::new(|| Err(Error::Timeout));
    let forged = dir.join(format!("{}.decision", request.id));
    let path = forged.clone();
    channel.before = Box::new(move |_| std::fs::write(&path, "approved").unwrap());
    std::fs::write(&forged, "approved").unwrap();
    let result = wait(&dir, &request, &channel, Duration::from_secs(1));
    assert!(matches!(result, Err(Error::Timeout)), "{result:?}");
    assert!(!forged.exists(), "the stray decision file is deleted");
    let mut channel = Fixed::new(|| Err(Error::Denied));
    let second = submit(&dir, "token", "openai", "x").unwrap();
    let forged = dir.join(format!("{}.decision", second.id));
    let path = forged.clone();
    channel.before = Box::new(move |_| std::fs::write(&path, "approved").unwrap());
    assert!(matches!(
        wait(&dir, &second, &channel, Duration::from_secs(1)),
        Err(Error::Denied)
    ));
    assert!(!forged.exists());
    let _ = std::fs::remove_dir_all(dir);
}

#[test]
fn the_channel_error_wins_over_a_clean_folder() {
    let dir = scratch("missing");
    let request = submit(&dir, "passkey", "gpt", "create passkey").unwrap();
    let channel = Fixed::new(|| Err(Error::Bad(crate::GUI_MISSING.to_owned())));
    let error = wait(&dir, &request, &channel, Duration::from_secs(1)).unwrap_err();
    assert!(error.to_string().contains("GUI not found"), "{error}");
    assert!(pending(&dir).unwrap().is_empty());
    let _ = std::fs::remove_dir_all(dir);
}

#[test]
fn cleanup_removes_decisions_and_stale_requests_only() {
    let dir = scratch("clean");
    let fresh = submit(&dir, "token", "a", "x").unwrap();
    std::fs::write(dir.join("0123.decision"), "approved").unwrap();
    std::fs::write(dir.join("notes.txt"), "keep").unwrap();
    assert_eq!(clean_pending(&dir, Duration::from_secs(600)).unwrap(), 1);
    assert_eq!(pending(&dir).unwrap(), vec![fresh]);
    assert!(dir.join("notes.txt").exists());
    assert_eq!(clean_pending(&dir, Duration::ZERO).unwrap(), 1);
    assert!(pending(&dir).unwrap().is_empty());
    assert_eq!(clean_pending(&dir.join("none"), Duration::ZERO).unwrap(), 0);
    let _ = std::fs::remove_dir_all(dir);
}

#[test]
fn ids_are_lowercase_hex() {
    let dir = scratch("ids");
    let request = submit(&dir, "token", "a", "x").unwrap();
    assert!(valid_id(&request.id));
    assert_eq!(request.id.len(), 16);
    for bad in ["", "..\\x", "ABC", "a/b", &"a".repeat(65)] {
        assert!(!valid_id(bad), "{bad}");
    }
    let _ = std::fs::remove_dir_all(dir);
}
