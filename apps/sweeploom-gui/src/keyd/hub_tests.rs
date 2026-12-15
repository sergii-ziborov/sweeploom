use std::sync::Arc;

use super::*;

fn request(id: &str) -> Request {
    Request {
        id: id.to_owned(),
        op: "token".to_owned(),
        name: "github".to_owned(),
        detail: "reveal token github".to_owned(),
        process: Some("sweeploom.exe (pid 7)".to_owned()),
        ..Request::default()
    }
}

#[test]
fn settle_approves_only_when_the_check_holds_and_a_failed_check_is_a_denial() {
    let hub = Hub::new(TIMEOUT);
    let t0 = Instant::now();
    assert_eq!(hub.admit(request("ok"), AGENT, t0), Admit::Queued);
    assert_eq!(hub.settle("ok", |row| row.id == "ok", t0), Settle::Approved);
    assert_eq!(hub.wait("ok"), ControlOutcome::Approved);
    for n in 0..STRIKES {
        let id = format!("x{n}");
        assert_eq!(hub.admit(request(&id), AGENT, t0), Admit::Queued);
        assert_eq!(hub.settle(&id, |_| false, t0), Settle::Refused);
        assert_eq!(hub.wait(&id), ControlOutcome::Denied);
    }
    assert_eq!(
        hub.admit(request("y"), AGENT, t0),
        Admit::Backoff,
        "refusals count"
    );
    assert_eq!(hub.settle("nope", |_| true, t0), Settle::Gone);
}

#[test]
fn the_listing_says_how_long_each_request_waited() {
    let hub = Hub::new(TIMEOUT);
    let t0 = Instant::now();
    assert_eq!(hub.admit(request("a"), AGENT, t0), Admit::Queued);
    let listing = hub.listing(t0 + Duration::from_secs(12));
    assert_eq!(listing.len(), 1);
    assert_eq!(listing[0].0, request("a"));
    assert_eq!(listing[0].1, Duration::from_secs(12));
}

const AGENT: &str = "c:\\tools\\sweeploom.exe";

#[test]
fn an_answer_reaches_the_waiting_thread() {
    let hub = Arc::new(Hub::new(Duration::from_secs(5)));
    let now = Instant::now();
    assert_eq!(hub.admit(request("a1"), AGENT, now), Admit::Queued);
    assert_eq!(hub.rows(), vec![request("a1")]);
    let waiter = {
        let hub = Arc::clone(&hub);
        std::thread::spawn(move || hub.wait("a1"))
    };
    assert!(hub.answer("a1", true, now));
    assert!(!hub.answer("a1", false, now), "a request is answered once");
    assert_eq!(waiter.join().unwrap(), ControlOutcome::Approved);
    assert!(hub.rows().is_empty() && hub.row("a1").is_none());
    assert!(!hub.answer("zz", true, now), "unknown ids approve nothing");
}

#[test]
fn at_most_five_cards_wait() {
    let hub = Hub::new(TIMEOUT);
    let now = Instant::now();
    for n in 0..MAX_PENDING {
        assert_eq!(
            hub.admit(request(&format!("{n}")), AGENT, now),
            Admit::Queued
        );
    }
    assert_eq!(hub.admit(request("f"), AGENT, now), Admit::Full);
    assert_eq!(hub.rows().len(), MAX_PENDING);
    assert!(hub.answer("0", true, now));
    assert_eq!(hub.wait("0"), ControlOutcome::Approved);
    assert_eq!(hub.admit(request("0"), AGENT, now), Admit::Queued);
    assert_eq!(
        hub.admit(request("1"), AGENT, now),
        Admit::Full,
        "an id waits once"
    );
}

#[test]
fn nobody_answering_is_a_timeout_and_the_card_goes() {
    let hub = Hub::new(Duration::from_millis(60));
    assert_eq!(
        hub.admit(request("t"), AGENT, Instant::now()),
        Admit::Queued
    );
    let started = Instant::now();
    assert_eq!(hub.wait("t"), ControlOutcome::Timeout);
    assert!(started.elapsed() >= Duration::from_millis(60));
    assert!(hub.rows().is_empty());
    assert!(
        !hub.answer("t", true, Instant::now()),
        "too late to approve"
    );
    assert_eq!(TIMEOUT, Duration::from_secs(60));
}

#[test]
fn three_denials_in_a_minute_deny_that_client_for_five_minutes() {
    let hub = Hub::new(TIMEOUT);
    let t0 = Instant::now();
    for n in 0..STRIKES {
        let id = format!("d{n}");
        assert_eq!(hub.admit(request(&id), AGENT, t0), Admit::Queued);
        assert!(hub.answer(&id, false, t0 + Duration::from_secs(n as u64)));
        assert_eq!(hub.wait(&id), ControlOutcome::Denied);
    }
    let later = t0 + Duration::from_secs(10);
    assert_eq!(hub.admit(request("x"), AGENT, later), Admit::Backoff);
    assert_eq!(
        hub.admit(request("y"), "c:\\other.exe", later),
        Admit::Queued
    );
    let after = t0 + Duration::from_secs(2) + BACKOFF + Duration::from_secs(1);
    assert_eq!(hub.admit(request("x"), AGENT, after), Admit::Queued);
}

#[test]
fn denials_spread_over_more_than_a_minute_do_not_add_up() {
    let hub = Hub::new(TIMEOUT);
    let t0 = Instant::now();
    for n in 0..STRIKES {
        let id = format!("s{n}");
        let at = t0 + STRIKE_WINDOW * n as u32;
        assert_eq!(hub.admit(request(&id), AGENT, at), Admit::Queued);
        assert!(hub.answer(&id, false, at));
        hub.wait(&id);
    }
    let end = t0 + STRIKE_WINDOW * STRIKES as u32;
    assert_eq!(hub.admit(request("ok"), AGENT, end), Admit::Queued);
}

#[test]
fn a_pipe_warning_is_kept_for_the_banner() {
    let hub = Hub::new(TIMEOUT);
    assert_eq!(hub.warning(), None);
    hub.set_warning("taken");
    assert_eq!(hub.warning().as_deref(), Some("taken"));
}
