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
fn the_one_line_banner_has_the_operation_and_the_quoted_name_and_no_site() {
    let row = PendingRow {
        user_name: Some("ada".into()),
        ..pending("1", "passkey", "x for evil.com", Some("chatgpt.com"))
    };
    let line = banner_line(&row, 2);
    assert_eq!(line, "Create passkey: \"x for evil.com\"  (2 waiting)");
    assert!(
        !line.contains("chatgpt.com"),
        "the site is on the card only"
    );
    assert_eq!(
        banner_line(&pending("2", "token", "openai", None), 1),
        "Reveal token: \"openai\""
    );
    let shown = describe(&row);
    assert_eq!(shown.account.as_deref(), Some("ada"));
    assert_eq!(shown.site.as_deref(), Some("chatgpt.com"));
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

#[test]
fn a_long_host_is_shown_in_full_and_never_cut_from_the_right() {
    let lure = "accounts.google.com.signin-verify-0123.evil.example";
    assert!(lure.len() <= MAX_HOST);
    let row = pending("1", "passkey", "gpt", Some(lure));
    assert_eq!(describe(&row).site.as_deref(), Some(lure), "in full");
    assert!(
        !banner_line(&row, 1).contains(lure),
        "the clipped one-line banner never carries a host"
    );
    let too_long = "accounts.google.com.signin-verify-0123456789.account-security.evil.example";
    assert!(too_long.len() > MAX_HOST);
    let cut = describe(&pending("2", "passkey", "gpt", Some(too_long)))
        .site
        .unwrap();
    assert!(
        cut.starts_with('\u{2026}') && cut.ends_with("evil.example"),
        "{cut}"
    );
    assert_eq!(cut.chars().count(), MAX_HOST);
}

#[test]
fn the_card_says_unlock_when_locked_and_foreign_only_with_another_vault() {
    for verifier in [None, Some(Verifier::Ready), Some(Verifier::Unusable)] {
        assert_eq!(card_note(Binding::Locked, verifier), Some(LOCKED));
        assert_eq!(card_note(Binding::Foreign, verifier), Some(FOREIGN));
    }
    assert_eq!(LOCKED, "Unlock the vault to approve.");
    assert_ne!(LOCKED, FOREIGN);
    assert_eq!(card_note(Binding::Bound, Some(Verifier::Ready)), None);
    assert_eq!(
        card_note(Binding::Bound, Some(Verifier::Absent)),
        Some(CLICK_WARNING)
    );
    assert!(Binding::Bound.approvable());
    assert!(!Binding::Locked.approvable() && !Binding::Foreign.approvable());
    assert_eq!(Binding::default(), Binding::Bound);
}
