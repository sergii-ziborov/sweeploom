//! `RealApi::decide`: answers go to the control pipe's hub, approve asks Hello first (stubbed).

use std::sync::atomic::{AtomicUsize, Ordering};
use std::sync::{Arc, Mutex};
use std::time::Instant;

use sweeploom_oskit::hello::HelloError;
use sweeploom_vault::ControlOutcome;

use super::*;
use crate::keyd::{Request, hub};

struct Stub {
    answer: Result<bool, HelloError>,
    calls: Arc<AtomicUsize>,
    message: Arc<Mutex<String>>,
}

impl HelloApi for Stub {
    fn supported(&self) -> bool {
        true
    }
    fn create(&self, _: &str) -> Result<(), HelloError> {
        Err(HelloError::Unsupported)
    }
    fn sign(&self, _: &str, _: &[u8; 32]) -> Result<Vec<u8>, HelloError> {
        Err(HelloError::Unsupported)
    }
    fn delete(&self, _: &str) -> Result<(), HelloError> {
        Ok(())
    }
    fn verify(&self, message: &str) -> Result<bool, HelloError> {
        self.calls.fetch_add(1, Ordering::SeqCst);
        *self.message.lock().unwrap() = message.to_owned();
        self.answer.clone()
    }
}

fn api(answer: Result<bool, HelloError>) -> (RealApi, Arc<AtomicUsize>, Arc<Mutex<String>>) {
    let calls = Arc::new(AtomicUsize::new(0));
    let message = Arc::new(Mutex::new(String::new()));
    let stub = Stub {
        answer,
        calls: Arc::clone(&calls),
        message: Arc::clone(&message),
    };
    (RealApi::with_hello(Box::new(stub)), calls, message)
}

/// Queue a request from its own client image (so denials of other tests never add up).
fn queue(id: &str) {
    let request = Request {
        id: id.to_owned(),
        op: "token".to_owned(),
        name: "github".to_owned(),
        detail: "reveal token github".to_owned(),
        process: None,
    };
    let client = format!("c:\\test\\{id}.exe");
    assert_eq!(
        hub().admit(request, &client, Instant::now()),
        crate::keyd::Admit::Queued
    );
}

#[test]
fn approve_asks_hello_then_answers_the_pipe() {
    let (api, calls, message) = api(Ok(true));
    queue("d0a1");
    assert!(api.pending().iter().any(|row| row.id == "d0a1"));
    api.decide("d0a1", true).unwrap();
    assert_eq!(calls.load(Ordering::SeqCst), 1);
    assert_eq!(
        *message.lock().unwrap(),
        "Allow SweepLoom to release the token \"github\" to an app (once)"
    );
    assert_eq!(hub().wait("d0a1"), ControlOutcome::Approved);
}

#[test]
fn a_cancelled_or_failed_hello_approves_nothing() {
    for (id, answer) in [("d0b1", Err(HelloError::Cancelled)), ("d0b2", Ok(false))] {
        let (api, _, _) = api(answer);
        queue(id);
        assert!(api.decide(id, true).is_err());
        assert!(hub().row(id).is_some(), "still waiting for a person");
        assert!(hub().answer(id, false, Instant::now()));
        assert_eq!(hub().wait(id), ControlOutcome::Denied);
    }
}

#[test]
fn without_hello_the_click_is_the_consent_and_deny_never_prompts() {
    let (api, calls, _) = api(Err(HelloError::Unsupported));
    queue("d0c1");
    api.decide("d0c1", true).unwrap();
    assert_eq!(hub().wait("d0c1"), ControlOutcome::Approved);
    queue("d0c2");
    api.decide("d0c2", false).unwrap();
    assert_eq!(hub().wait("d0c2"), ControlOutcome::Denied);
    assert_eq!(calls.load(Ordering::SeqCst), 1, "deny does not ask Hello");
    assert!(api.decide("d0c3", true).is_err(), "an unknown id is gone");
    assert_eq!(calls.load(Ordering::SeqCst), 1);
}

#[test]
fn the_cli_passphrase_must_open_the_session_vault_not_the_folder_setting() {
    use crate::keyd::{PassCheck, VaultPass};
    use sweeploom_vault::{KdfParams, Layout};

    let dir = std::env::temp_dir().join(format!("sweeploom-gui-pass-{}", std::process::id()));
    let _ = std::fs::remove_dir_all(&dir);
    let _guard = crate::screens::vault::support::app_data(&dir);
    let real = dir.join("real");
    sweeploom_vault::create_with(&real, "real-pass-ok", KdfParams::FAST).unwrap();
    let dek = sweeploom_vault::unlock(&real, "real-pass-ok").unwrap();
    let layout = Layout::current();
    layout
        .save_session_with(sweeploom_vault::default_seal(), &real, &dek, None)
        .unwrap();
    // An agent makes its own vault with a passphrase it knows and points the folder setting at it.
    let fake = dir.join("fake");
    sweeploom_vault::create_with(&fake, "agent-pass-ok", KdfParams::FAST).unwrap();
    layout.save_folder(&fake).unwrap();
    let pass = VaultPass(Mutex::new(()));
    assert!(!pass.check("agent-pass-ok"));
    assert!(!pass.check("wrong-pass-no"));
    assert!(pass.check("real-pass-ok"));
    layout.clear_session().unwrap();
    assert!(
        !pass.check("real-pass-ok"),
        "a locked vault approves nothing"
    );
    drop(_guard);
    let _ = std::fs::remove_dir_all(&dir);
}
