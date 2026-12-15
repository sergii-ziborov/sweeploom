//! The approvals banner: what a request shows, the review delay, and the card's notes.

use super::*;

fn pending(id: &str, op: &str, name: &str, rp: Option<&str>) -> PendingRow {
    PendingRow {
        id: id.into(),
        op: op.into(),
        name: name.into(),
        rp_id: rp.map(str::to_owned),
        ..PendingRow::default()
    }
}

#[test]
fn the_card_note_follows_the_verifier_the_approval_checks() {
    assert_eq!(confirm_note(Some(Verifier::Ready)), None);
    assert_eq!(confirm_note(Some(Verifier::Absent)), Some(CLICK_WARNING));
    assert_eq!(confirm_note(None), Some(CLICK_WARNING));
    assert_eq!(confirm_note(Some(Verifier::Unusable)), Some(HELLO_BUSY));
}

#[test]
fn a_name_cannot_pass_for_the_site_in_the_banner() {
    let row = PendingRow {
        user_name: Some("ada".into()),
        ..pending("1", "passkey", "x for evil.com", Some("chatgpt.com"))
    };
    assert_eq!(
        banner_line(&row, 2),
        "Create passkey: \"x for evil.com\" for chatgpt.com  (2 waiting)"
    );
    assert_eq!(describe(&row).account.as_deref(), Some("ada"));
}

#[test]
fn a_request_is_described_by_fixed_fields_cut_and_cleaned() {
    let long = "x".repeat(80);
    let shown = describe(&pending(
        "1",
        "passkey",
        &format!("a\u{202e}{long}"),
        Some("example.com"),
    ));
    assert_eq!(shown.op, "Create passkey");
    assert_eq!(shown.name.chars().count(), 40);
    assert!(!shown.name.contains('\u{202e}'));
    assert_eq!(shown.site.as_deref(), Some("example.com"));
    assert_eq!(
        describe(&pending("2", "token", "openai", None)).op,
        "Reveal token"
    );
}

#[test]
fn approve_waits_a_second_after_review_opened() {
    let mut approvals = Approvals::default();
    let t0 = Instant::now();
    approvals.set(vec![pending("1", "token", "openai", None)], t0);
    assert!(!approvals.approve_ready("1", t0), "review is not open yet");
    approvals.open_review(t0);
    assert!(approvals.reviewing("1"));
    assert!(!approvals.approve_ready("1", t0 + Duration::from_millis(900)));
    assert!(approvals.approve_ready("1", t0 + Duration::from_secs(1)));
}

#[test]
fn a_review_of_a_request_that_vanished_closes() {
    let mut approvals = Approvals::default();
    let t0 = Instant::now();
    approvals.set(vec![pending("1", "token", "a", None)], t0);
    approvals.open_review(t0);
    approvals.set(Vec::new(), t0 + POLL);
    assert!(!approvals.reviewing("1") && !approvals.any());
    assert!(approvals.due(t0 + POLL + POLL));
}

#[test]
fn a_pipe_warning_shows_and_an_answer_in_flight_clears_when_the_request_goes() {
    let mut approvals = Approvals {
        warning: Some("pipe taken".into()),
        ..Approvals::default()
    };
    assert!(approvals.any() && approvals.current().is_none());
    let t0 = Instant::now();
    approvals.set(vec![pending("1", "token", "a", None)], t0);
    approvals.deciding = Some("1".into());
    assert!(approvals.deciding("1"));
    approvals.set(Vec::new(), t0 + POLL);
    assert!(!approvals.deciding("1"));
}
