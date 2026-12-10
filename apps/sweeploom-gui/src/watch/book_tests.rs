use std::path::PathBuf;

use super::*;
use crate::watch::catalog::by_id;
use crate::watch::fixtures::at;
use crate::watch::places::actor_key;
use crate::watch::types::Actor;

const HOUR: u64 = 3600;
const DAY: u64 = 24 * HOUR;

fn finding(rule: &'static str, severity: Severity, target: &str, key: &str) -> Finding {
    let mut finding = Finding::unknown(
        rule,
        severity,
        target.to_owned(),
        format!("{rule} {target}"),
    )
    .evidence(key, format!("evidence {key}"));
    finding.actor_key = format!("actor-{target}");
    finding
}

fn only(book: &Book) -> &Alert {
    assert_eq!(book.alerts.len(), 1);
    &book.alerts[0]
}

#[test]
fn the_same_finding_folds_into_one_alert_and_counts_new_evidence_only() {
    let mut book = Book::default();
    assert!(
        book.fold(finding("net.beacon", Severity::Low, "a", "1"), at(0))
            .is_some()
    );
    assert!(
        book.fold(finding("net.beacon", Severity::Low, "a", "1"), at(5))
            .is_none()
    );
    assert_eq!(only(&book).count, 1);
    assert_eq!(only(&book).last_seen, at(5));
    book.fold(finding("net.beacon", Severity::Low, "a", "2"), at(10));
    assert_eq!(only(&book).count, 2);
    assert_eq!(
        only(&book).evidence.front().map(|e| e.key.as_str()),
        Some("2")
    );
    book.fold(finding("net.beacon", Severity::Medium, "a", "2"), at(15));
    assert_eq!(only(&book).severity, Severity::Medium);
}

#[test]
fn a_dismissed_alert_reopens_only_when_it_rises_or_returns_a_day_later() {
    let mut book = Book::default();
    let id = book
        .fold(finding("app.temp_exe", Severity::Low, "a", "1"), at(0))
        .expect("new");
    book.dismiss(id, at(10));
    assert!(
        book.fold(finding("app.temp_exe", Severity::Low, "a", "2"), at(HOUR))
            .is_none()
    );
    assert!(only(&book).state.is_dismissed());
    assert_eq!(only(&book).count, 2);
    let again = book.fold(
        finding("app.temp_exe", Severity::Low, "a", "3"),
        at(DAY + 20),
    );
    assert_eq!(again, Some(id));
    assert_eq!(only(&book).state, AlertState::New);
    assert!(only(&book).refired);

    let mut book = Book::default();
    let id = book
        .fold(finding("app.temp_exe", Severity::Low, "a", "1"), at(0))
        .expect("new");
    book.dismiss(id, at(10));
    assert_eq!(
        book.fold(finding("app.temp_exe", Severity::Medium, "a", "1"), at(20)),
        Some(id)
    );
    assert_eq!(only(&book).state, AlertState::New);
}

#[test]
fn undo_and_restore_bring_a_dismissed_alert_back() {
    let mut book = Book::default();
    let id = book
        .fold(finding("net.beacon", Severity::Low, "a", "1"), at(0))
        .expect("new");
    book.mark_seen(id);
    book.dismiss(id, at(1));
    book.undo_dismiss();
    assert_eq!(only(&book).state, AlertState::Seen);
    book.dismiss(id, at(2));
    book.restore(id);
    assert_eq!(only(&book).state, AlertState::Seen);
}

#[test]
fn a_mute_drops_new_findings_and_dismisses_existing_ones() {
    let mut book = Book::default();
    let rule = by_id("net.beacon").expect("rule");
    book.fold(finding("net.beacon", Severity::Low, "a", "1"), at(0));
    book.fold(finding("net.odd_port", Severity::Medium, "a", "1"), at(0));
    book.mute(
        Mute::RuleApp(rule, "actor-a".to_owned()),
        "a".to_owned(),
        at(5),
    );
    let beacon = book
        .alerts
        .iter()
        .find(|alert| alert.rule.id == "net.beacon")
        .expect("kept");
    assert!(beacon.state.is_dismissed());
    let odd = book
        .alerts
        .iter()
        .find(|alert| alert.rule.id == "net.odd_port")
        .expect("kept");
    assert!(!odd.state.is_dismissed());
    assert!(
        book.fold(finding("net.beacon", Severity::High, "a", "2"), at(10))
            .is_none()
    );
    book.mute(Mute::App("actor-a".to_owned()), "a".to_owned(), at(11));
    assert!(book.alerts.iter().all(|alert| alert.state.is_dismissed()));
    book.unmute(0);
    book.unmute(0);
    assert!(book.mutes.is_empty());
}

#[test]
fn a_turned_off_rule_is_not_folded() {
    let mut book = Book::default();
    book.set_enabled(by_id("net.beacon").expect("rule"), false);
    assert!(
        book.fold(finding("net.beacon", Severity::Low, "a", "1"), at(0))
            .is_none()
    );
    assert!(book.alerts.is_empty());
}

#[test]
fn mark_all_seen_clears_every_new_alert() {
    let mut book = Book::default();
    book.fold(finding("net.beacon", Severity::Low, "a", "1"), at(0));
    book.fold(finding("net.beacon", Severity::High, "b", "1"), at(0));
    assert_eq!(book.new_count(), 1);
    book.mark_all_seen();
    assert!(
        book.alerts
            .iter()
            .all(|alert| alert.state == AlertState::Seen)
    );
    assert_eq!(book.new_count(), 0);
}

#[test]
fn the_cap_evicts_dismissed_first_then_low() {
    let mut book = Book::default();
    let first = book
        .fold(
            finding("net.beacon", Severity::High, "dismissed", "1"),
            at(0),
        )
        .expect("new");
    book.dismiss(first, at(1));
    book.fold(finding("net.beacon", Severity::Low, "low", "1"), at(2));
    for n in 0..MAX_ALERTS - 2 {
        book.fold(
            finding("net.odd_port", Severity::Medium, &format!("m{n}"), "1"),
            at(3),
        );
    }
    assert_eq!(book.alerts.len(), MAX_ALERTS);
    book.fold(
        finding("net.odd_port", Severity::Medium, "one more", "1"),
        at(4),
    );
    book.trim();
    assert_eq!(book.alerts.len(), MAX_ALERTS);
    assert!(book.get(first).is_none());
    book.fold(
        finding("net.odd_port", Severity::Medium, "and another", "1"),
        at(5),
    );
    book.trim();
    assert!(
        book.alerts
            .iter()
            .all(|alert| alert.severity == Severity::Medium)
    );
    assert_eq!(book.keys.len(), MAX_ALERTS);
}

#[test]
fn old_alerts_are_purged_after_fourteen_days_and_dismissed_after_seven() {
    let mut book = Book::default();
    book.fold(finding("net.beacon", Severity::Low, "open", "1"), at(0));
    let gone = book
        .fold(
            finding("net.beacon", Severity::Low, "dismissed", "1"),
            at(0),
        )
        .expect("new");
    book.dismiss(gone, at(0));
    book.tidy(at(8 * DAY), &|_| true);
    assert_eq!(book.alerts.len(), 1);
    assert_eq!(book.alerts[0].target, "open");
    book.tidy(at(13 * DAY), &|_| true);
    assert_eq!(book.alerts.len(), 1);
    book.tidy(at(15 * DAY), &|_| true);
    assert!(book.alerts.is_empty() && book.keys.is_empty());
}

#[test]
fn actor_keys_ignore_version_folders() {
    let key = |exe: &str| {
        let actor = Actor {
            name: "x.exe".to_owned(),
            exe: Some(PathBuf::from(exe)),
        };
        actor_key(&actor, true)
    };
    assert_eq!(
        key(r"C:\Users\demo\AppData\Local\Discord\app-1.0.9172\Discord.exe"),
        key(r"C:\Users\demo\AppData\Local\Discord\app-1.0.9180\Discord.exe"),
    );
    assert_eq!(
        key(r"C:\Program Files\Google\Chrome\Application\131.0.1\chrome.exe"),
        r"c:\program files\google\chrome\application\*\chrome.exe",
    );
    let nameless = Actor {
        name: "Agent.EXE".to_owned(),
        exe: None,
    };
    assert_eq!(actor_key(&nameless, true), "agent");
}

#[test]
fn fold_stays_within_the_slack_and_finds_alerts_after_removals() {
    let mut book = Book::default();
    for n in 0..MAX_ALERTS * 3 {
        book.fold(
            finding("net.beacon", Severity::Low, &format!("a{n}"), "1"),
            at(n as u64),
        );
        assert!(book.alerts.len() <= MAX_ALERTS + 64);
    }
    book.trim();
    assert_eq!(book.alerts.len(), MAX_ALERTS);
    let last = format!("a{}", MAX_ALERTS * 3 - 1);
    let gap = MAX_ALERTS as u64 * 3;
    assert!(
        book.fold(finding("net.beacon", Severity::Low, &last, "2"), at(gap))
            .is_none()
    );
    let alert = book.alerts.last().expect("kept");
    assert_eq!(alert.count, 2);
}
