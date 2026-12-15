use std::path::PathBuf;
use std::sync::Arc;

use super::*;

/// A vault whose passphrase is `right`, without Argon2.
struct Fixed;

impl PassCheck for Fixed {
    fn check(&self, passphrase: &str) -> bool {
        passphrase == "right"
    }
}

fn agent() -> Client {
    Client::of(Some(42), Some(&PathBuf::from("C:\\Tools\\sweeploom.exe")))
}

fn consent(id: &str) -> String {
    format!(
        "{{\"v\":1,\"op\":\"consent\",\"id\":\"{id}\",\"kind\":\"token\",\"name\":\"github\",\"detail\":\"reveal token github\"}}"
    )
}

/// Send a consent request on a thread, as a pipe connection would.
fn ask(hub: &Arc<Hub>, id: &str) -> std::thread::JoinHandle<Option<String>> {
    let line = consent(id);
    let thread = {
        let hub = Arc::clone(hub);
        std::thread::spawn(move || handle(&hub, &Fixed, &line, &agent()))
    };
    for _ in 0..1000 {
        if hub.row(id).is_some() || thread.is_finished() {
            break;
        }
        std::thread::sleep(Duration::from_millis(5));
    }
    thread
}

fn ok(value: bool) -> Option<String> {
    Some(encode_ok(value))
}

#[test]
fn the_card_shows_the_client_process_from_the_pipe() {
    let client = agent();
    assert_eq!(client.key, "c:\\tools\\sweeploom.exe");
    assert_eq!(client.label.as_deref(), Some("sweeploom.exe (pid 42)"));
    assert_eq!(Client::of(None, None).label, None);
    let hub = Arc::new(Hub::new(Duration::from_secs(5)));
    let waiter = ask(&hub, "a1");
    let row = hub.row("a1").unwrap();
    assert_eq!(row.process.as_deref(), Some("sweeploom.exe (pid 42)"));
    assert_eq!((row.op.as_str(), row.name.as_str()), ("token", "github"));
    assert!(hub.answer("a1", true, Instant::now()));
    assert_eq!(
        waiter.join().unwrap(),
        Some(ControlOutcome::Approved.encode())
    );
}

#[test]
fn malformed_or_unknown_lines_get_no_answer() {
    let hub = Hub::new(Duration::from_secs(1));
    for line in [
        "",
        "{",
        "approved",
        "{\"v\":1,\"op\":\"decide\",\"id\":\"a1\"}",
    ] {
        assert_eq!(handle(&hub, &Fixed, line, &agent()), None, "{line}");
    }
}

#[test]
fn approve_from_the_cli_needs_the_vault_passphrase() {
    let hub = Arc::new(Hub::new(Duration::from_secs(5)));
    let waiter = ask(&hub, "b2");
    let wrong = "{\"v\":1,\"op\":\"approve\",\"id\":\"b2\",\"passphrase\":\"wrong\"}";
    assert_eq!(handle(&hub, &Fixed, wrong, &agent()), ok(false));
    assert!(
        hub.row("b2").is_some(),
        "a wrong passphrase approves nothing"
    );
    let unknown = "{\"v\":1,\"op\":\"approve\",\"id\":\"ffff\",\"passphrase\":\"right\"}";
    assert_eq!(handle(&hub, &Fixed, unknown, &agent()), ok(false));
    let right = "{\"v\":1,\"op\":\"approve\",\"id\":\"b2\",\"passphrase\":\"right\"}";
    assert_eq!(handle(&hub, &Fixed, right, &agent()), ok(true));
    assert_eq!(
        waiter.join().unwrap(),
        Some(ControlOutcome::Approved.encode())
    );
}

#[test]
fn anyone_may_deny() {
    let hub = Arc::new(Hub::new(Duration::from_secs(5)));
    let waiter = ask(&hub, "c3");
    let deny = "{\"v\":1,\"op\":\"deny\",\"id\":\"c3\"}";
    let stranger = Client::of(None, None);
    assert_eq!(handle(&hub, &Fixed, deny, &stranger), ok(true));
    assert_eq!(
        waiter.join().unwrap(),
        Some(ControlOutcome::Denied.encode())
    );
    assert_eq!(handle(&hub, &Fixed, deny, &stranger), ok(false));
}

#[test]
fn a_full_hub_or_a_backoff_denies_at_once() {
    let hub = Arc::new(Hub::new(Duration::from_secs(5)));
    let waiters: Vec<_> = (0..super::super::hub::MAX_PENDING)
        .map(|n| ask(&hub, &format!("d{n}")))
        .collect();
    assert_eq!(hub.rows().len(), super::super::hub::MAX_PENDING);
    let line = consent("e0");
    assert_eq!(
        handle(&hub, &Fixed, &line, &agent()),
        Some(ControlOutcome::Denied.encode())
    );
    for (n, waiter) in waiters.into_iter().enumerate() {
        assert!(hub.answer(&format!("d{n}"), false, Instant::now()));
        assert!(waiter.join().unwrap().unwrap().contains("denied"));
    }
    // Five denials from one image: it is in backoff now.
    let line = consent("e1");
    assert_eq!(
        handle(&hub, &Fixed, &line, &agent()),
        Some(ControlOutcome::Denied.encode())
    );
    assert!(hub.rows().is_empty(), "a request in backoff never shows");
}

#[test]
fn nobody_deciding_answers_timeout() {
    let hub = Hub::new(Duration::from_millis(50));
    let line = consent("f5");
    assert_eq!(
        handle(&hub, &Fixed, &line, &agent()),
        Some(ControlOutcome::Timeout.encode())
    );
}

#[cfg(windows)]
#[path = "control_pipe_tests.rs"]
mod pipe;
