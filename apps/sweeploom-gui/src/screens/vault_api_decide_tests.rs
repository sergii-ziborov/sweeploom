//! `RealApi::decide`: answers go to the control pipe's hub, approve needs the request to be bound
//! to the unlocked vault, then asks Hello (stubbed). Real vaults with cheap Argon2 settings.

use std::path::PathBuf;
use std::sync::atomic::{AtomicUsize, Ordering};
use std::sync::{Arc, Mutex};
use std::time::Instant;

use sweeploom_oskit::hello::HelloError;
use sweeploom_vault::{ControlOutcome, Dek, KdfParams, Layout, Pending, PlainSeal};

use super::*;
use crate::keyd::{Request, hub};
use crate::screens::vault::api::Binding;
use crate::screens::vault::approvals::FOREIGN;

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

/// This app's unlocked vault (`mine`) and another vault (`other`), e.g. one an agent made.
struct Vaults {
    _guard: crate::screens::vault::support::AppData,
    dir: PathBuf,
    mine: Dek,
    other: Dek,
}

impl Drop for Vaults {
    fn drop(&mut self) {
        let _ = std::fs::remove_dir_all(&self.dir);
    }
}

fn vault(folder: &std::path::Path, pass: &str) -> Dek {
    sweeploom_vault::create_with(folder, pass, KdfParams::FAST).unwrap();
    sweeploom_vault::unlock(folder, pass).unwrap()
}

fn vaults(tag: &str) -> Vaults {
    let dir =
        std::env::temp_dir().join(format!("sweeploom-gui-decide-{tag}-{}", std::process::id()));
    let _ = std::fs::remove_dir_all(&dir);
    let guard = crate::screens::vault::support::app_data(&dir);
    let mine = vault(&dir.join("mine"), "mine-pass-ok");
    Layout::current()
        .save_session_with(&PlainSeal, &dir.join("mine"), &mine, None)
        .unwrap();
    let other = vault(&dir.join("other"), "other-pass-ok");
    Vaults {
        _guard: guard,
        dir,
        mine,
        other,
    }
}

/// Queue a request bound to `dek`, from its own client image (so denials never add up).
fn queue(id: &str, dek: &Dek) {
    let mut pending = Pending::new("token", "github", "reveal token github");
    pending.id = id.to_owned();
    pending.bind(dek);
    let client = format!("c:\\test\\{id}.exe");
    assert_eq!(
        hub().admit(
            Request::from_pending(pending, None),
            &client,
            Instant::now()
        ),
        crate::keyd::Admit::Queued
    );
}

#[test]
fn approve_asks_hello_then_answers_the_pipe() {
    let vaults = vaults("hello");
    let (api, calls, message) = api(Ok(true));
    queue("d0a1", &vaults.mine);
    let row = api
        .pending()
        .into_iter()
        .find(|row| row.id == "d0a1")
        .unwrap();
    assert_eq!(row.binding, Binding::Bound);
    api.decide("d0a1", true).unwrap();
    assert_eq!(calls.load(Ordering::SeqCst), 1);
    assert_eq!(
        *message.lock().unwrap(),
        "Allow SweepLoom to release the token \"github\" to an app (once)"
    );
    assert_eq!(hub().wait("d0a1"), ControlOutcome::Approved);
}

#[test]
fn a_cancelled_failed_or_busy_hello_approves_nothing() {
    let vaults = vaults("refuse");
    let answers = [
        ("d0b1", Err(HelloError::Cancelled)),
        ("d0b2", Ok(false)),
        ("d0b3", Err(HelloError::Failed("busy".into()))),
    ];
    for (id, answer) in answers {
        let busy = matches!(answer, Err(HelloError::Failed(_)));
        let (api, _, _) = api(answer);
        queue(id, &vaults.mine);
        let error = api.decide(id, true).unwrap_err();
        if busy {
            assert!(error.text.contains("try again"), "{}", error.text);
        }
        assert!(hub().row(id).is_some(), "still waiting for a person");
        assert!(hub().answer(id, false, Instant::now()));
        assert_eq!(hub().wait(id), ControlOutcome::Denied);
    }
}

#[test]
fn without_hello_the_click_is_the_consent_and_deny_never_prompts() {
    let vaults = vaults("click");
    let (api, calls, _) = api(Err(HelloError::Unsupported));
    queue("d0c1", &vaults.mine);
    api.decide("d0c1", true).unwrap();
    assert_eq!(hub().wait("d0c1"), ControlOutcome::Approved);
    queue("d0c2", &vaults.mine);
    api.decide("d0c2", false).unwrap();
    assert_eq!(hub().wait("d0c2"), ControlOutcome::Denied);
    assert_eq!(calls.load(Ordering::SeqCst), 1, "deny does not ask Hello");
    assert!(api.decide("d0c3", true).is_err(), "an unknown id is gone");
    assert_eq!(calls.load(Ordering::SeqCst), 1);
}

#[test]
fn a_click_cannot_approve_a_request_of_another_vault() {
    let vaults = vaults("foreign");
    let (api, calls, _) = api(Ok(true));
    queue("d0d1", &vaults.other);
    let row = api
        .pending()
        .into_iter()
        .find(|row| row.id == "d0d1")
        .unwrap();
    assert_eq!(
        row.binding,
        Binding::Foreign,
        "the card says so before anyone clicks"
    );
    let error = api.decide("d0d1", true).unwrap_err();
    assert!(error.text.contains(FOREIGN), "{}", error.text);
    assert_eq!(calls.load(Ordering::SeqCst), 0, "no Hello prompt for it");
    assert_eq!(hub().wait("d0d1"), ControlOutcome::Denied);
}

#[test]
fn a_locked_app_approves_nothing() {
    let vaults = vaults("locked");
    let (api, calls, _) = api(Ok(true));
    queue("d0e1", &vaults.mine);
    Layout::current().clear_session().unwrap();
    assert!(
        api.pending()
            .into_iter()
            .any(|row| row.id == "d0e1" && row.binding == Binding::Locked)
    );
    let error = api.decide("d0e1", true).unwrap_err();
    assert!(error.text.contains("Unlock"), "{}", error.text);
    assert_eq!(calls.load(Ordering::SeqCst), 0);
    assert!(hub().answer("d0e1", false, Instant::now()));
    assert_eq!(hub().wait("d0e1"), ControlOutcome::Denied);
}

#[test]
fn the_cli_passphrase_must_open_the_session_vault_and_match_the_binding() {
    use crate::keyd::{PassCheck, VaultPass};

    let vaults = vaults("pass");
    let layout = Layout::current();
    let mut real = Pending::new("token", "bank", "reveal token bank");
    real.bind(&vaults.mine);
    let real = Request::from_pending(real, None);
    // An agent makes its own vault with a passphrase it knows and points the folder setting at it.
    layout.save_folder(&vaults.dir.join("other")).unwrap();
    let pass = VaultPass(Mutex::new(()));
    assert!(pass.open("other-pass-ok").is_none());
    assert!(pass.open("wrong-pass-no").is_none());
    let bound = pass.open("mine-pass-ok").unwrap();
    assert!(bound(&real));
    // The same app started on the agent's data folder: its session is the agent's vault, so the
    // agent's passphrase opens it, but the request was bound to the person's vault.
    layout
        .save_session_with(&PlainSeal, &vaults.dir.join("other"), &vaults.other, None)
        .unwrap();
    let elsewhere = pass.open("other-pass-ok").unwrap();
    assert!(!elsewhere(&real), "an app on another vault cannot approve");
    layout.clear_session().unwrap();
    assert!(
        pass.open("mine-pass-ok").is_none(),
        "a locked vault approves nothing"
    );
}
