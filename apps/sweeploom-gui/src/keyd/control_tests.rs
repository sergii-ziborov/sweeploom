use std::path::PathBuf;
use std::sync::Arc;

use super::*;

/// The binding of requests from this PC's vault, and of requests from another vault.
const MINE: &str = "aaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaa";
const OTHER: &str = "bbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbb";

/// A vault whose passphrase is `right` and whose requests carry `MINE`, without Argon2.
struct Fixed;

impl PassCheck for Fixed {
    fn open(&self, passphrase: &str) -> Option<Bound> {
        (passphrase == "right").then(|| Box::new(|row: &Request| row.binding == MINE) as Bound)
    }
}

fn agent() -> Client {
    Client::of(Some(42), Some(&PathBuf::from("C:\\Tools\\sweeploom.exe")))
}

fn consent(id: &str) -> String {
    consent_bound(id, MINE)
}

fn consent_bound(id: &str, binding: &str) -> String {
    format!(
        "{{\"v\":1,\"op\":\"consent\",\"id\":\"{id}\",\"kind\":\"token\",\"name\":\"github\",\"detail\":\"reveal token github\",\"binding\":\"{binding}\"}}"
    )
}

/// Send a consent request on a thread, as a pipe connection would.
fn ask(hub: &Arc<Hub>, id: &str) -> std::thread::JoinHandle<Option<String>> {
    ask_line(hub, id, consent(id))
}

fn ask_line(hub: &Arc<Hub>, id: &str, line: String) -> std::thread::JoinHandle<Option<String>> {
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

#[test]
fn the_right_passphrase_for_a_request_of_another_vault_denies_it() {
    let hub = Arc::new(Hub::new(Duration::from_secs(5)));
    let waiter = ask_line(&hub, "a7", consent_bound("a7", OTHER));
    let right = "{\"v\":1,\"op\":\"approve\",\"id\":\"a7\",\"passphrase\":\"right\"}";
    assert_eq!(handle(&hub, &Fixed, right, &agent()), ok(false));
    assert_eq!(
        waiter.join().unwrap(),
        Some(ControlOutcome::Denied.encode()),
        "refused and denied, not left waiting"
    );
}

#[test]
fn show_and_list_answer_the_hubs_cleaned_rows_and_change_nothing() {
    let hub = Arc::new(Hub::new(Duration::from_secs(5)));
    let line = format!(
        "{{\"v\":1,\"op\":\"consent\",\"id\":\"b8\",\"kind\":\"passkey\",\"name\":\"gpt\\u202e for evil.com\",\"detail\":\"create passkey for evil.com\",\"binding\":\"{MINE}\",\"rp_id\":\"chatgpt.com\",\"user_name\":\"ada\"}}"
    );
    let waiter = ask_line(&hub, "b8", line);
    let shown = handle(
        &hub,
        &Fixed,
        "{\"v\":1,\"op\":\"show\",\"id\":\"b8\"}",
        &agent(),
    )
    .unwrap();
    let rows = sweeploom_vault::decode_rows(&shown).unwrap();
    assert_eq!(rows.len(), 1);
    let row = &rows[0];
    assert_eq!((row.id.as_str(), row.op.as_str()), ("b8", "passkey"));
    assert_eq!(row.name, "gpt for evil.com", "control characters stripped");
    assert_eq!(
        row.rp_id.as_deref(),
        Some("chatgpt.com"),
        "the rp field, not the name"
    );
    assert_eq!(row.user_name.as_deref(), Some("ada"));
    assert_eq!(row.process.as_deref(), Some("sweeploom.exe (pid 42)"));
    let none = handle(
        &hub,
        &Fixed,
        "{\"v\":1,\"op\":\"show\",\"id\":\"ffff\"}",
        &agent(),
    );
    assert_eq!(
        sweeploom_vault::decode_rows(&none.unwrap()).unwrap(),
        Vec::new()
    );
    let listed = handle(&hub, &Fixed, "{\"v\":1,\"op\":\"list\"}", &agent()).unwrap();
    assert_eq!(sweeploom_vault::decode_rows(&listed).unwrap(), rows);
    assert!(hub.row("b8").is_some(), "reading changes nothing");
    assert!(hub.answer("b8", false, Instant::now()));
    assert!(waiter.join().unwrap().unwrap().contains("denied"));
}

#[cfg(windows)]
#[test]
fn a_release_build_serves_only_the_default_known_folder_plus_the_app_folder() {
    let profile = Path::new("C:\\Users\\Ann");
    let known = Path::new("C:\\Users\\Ann\\AppData\\Roaming");
    let own = known.join("sweeploom");
    let serve = |root: &Path, known, profile, debug| may_serve(root, known, profile, debug);
    assert!(
        serve(&own, Some(known), Some(profile), false),
        "the profile's own folder"
    );
    assert!(
        serve(
            Path::new("c:\\users\\ann\\appdata\\roaming\\SweepLoom\\"),
            Some(Path::new("c:/USERS/ann/AppData/Roaming/")),
            Some(Path::new("C:\\Users\\Ann\\")),
            false
        ),
        "case, slashes and a trailing separator do not matter"
    );
    // APPDATA / USERPROFILE / SWEEPLOOM_APP_DATA moved the folder: the shell says otherwise.
    for moved in [
        "C:\\Temp\\evil\\sweeploom",
        "C:\\Users\\Ann\\AppData\\Roaming",
        "C:\\Users\\Ann\\AppData\\Roaming\\sweeploom\\inner",
        "C:\\Users\\Ann\\AppData\\Roaming\\sweeploom-x",
    ] {
        let moved = Path::new(moved);
        assert!(
            !serve(moved, Some(known), Some(profile), false),
            "{moved:?}"
        );
    }
    assert!(!serve(&own, None, Some(profile), false), "no known folder");
    assert!(!serve(&own, Some(known), None, false), "no profile folder");
    assert!(!serve(&own, None, None, false));
    assert!(serve(Path::new("C:\\Temp\\x"), Some(known), None, true));
    assert!(serve(Path::new("C:\\Temp\\x"), None, None, true), "debug");
    for name in ["SWEEPLOOM_APP_DATA", "APPDATA", "USERPROFILE"] {
        assert!(ISOLATED.contains(name), "{name}");
    }
}

#[cfg(windows)]
#[test]
fn a_redirected_roaming_folder_serves_nothing_even_when_the_data_folder_follows_it() {
    // `HKCU\...\User Shell Folders` moved Roaming AppData: the shell answers with the new place,
    // and the data folder is under it, so only the profile comparison catches it.
    let profile = Path::new("C:\\Users\\Ann");
    for redirected in [
        "D:\\Redirect\\Roaming",
        "C:\\Users\\Ann\\AppData\\Local",
        "C:\\Users\\Bob\\AppData\\Roaming",
    ] {
        let known = Path::new(redirected);
        let root = known.join("sweeploom");
        assert!(
            !may_serve(&root, Some(known), Some(profile), false),
            "{redirected}"
        );
    }
}
#[cfg(windows)]
#[path = "control_pipe_tests.rs"]
mod pipe;
