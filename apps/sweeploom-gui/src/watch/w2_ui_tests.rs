use std::time::SystemTime;

use super::*;
use crate::watch::book::Book;
use crate::watch::finding::Finding;

fn alert(rule: &'static str, severity: Severity, state: AlertState) -> Alert {
    let mut book = Book::default();
    let finding = Finding::unknown(rule, severity, "t".to_owned(), "title".to_owned());
    book.fold(finding, SystemTime::UNIX_EPOCH)
        .expect("a catalog rule folds");
    let mut alert = book.alerts.remove(0);
    alert.state = state;
    alert
}

#[test]
fn only_a_new_medium_wifi_alert_adds_a_toast() {
    let new = AlertState::New;
    assert!(toasts(&alert("net.wifi_deauth", Severity::Medium, new)));
    assert!(!toasts(&alert("net.wifi_deauth", Severity::Low, new)));
    assert!(!toasts(&alert(
        "net.wifi_deauth",
        Severity::Medium,
        AlertState::Seen
    )));
    assert!(!toasts(&alert("app.spike", Severity::Medium, new)));
}

#[test]
fn only_wifi_alerts_have_a_card_and_only_watch_2_rules_have_words() {
    let a = alert("app.spike", Severity::Low, AlertState::New);
    assert!(!has_card(&a) && text("app.spike").is_some());
    assert!(has_card(&alert(
        "net.wifi_deauth",
        Severity::Low,
        AlertState::New
    )));
    assert!(text("net.new_listener").is_none());
    let watch = Watch::inert();
    shown(|s| s.wifi = None);
    assert!(status(&watch, "net.wifi_deauth").is_none() && status_line(&watch).is_none());
    shown(|s| s.wifi = Some(Status::NoAdapter));
    assert_eq!(
        status(&watch, "net.wifi_deauth").map(|s| s.0),
        Some("No Wi-Fi adapter")
    );
    assert!(status(&watch, "app.spike").is_none());
    shown(|s| s.wifi = Some(Status::Listening(Backend::WindowsWlan)));
    assert_eq!(
        wifi_line().as_deref(),
        Some("Wi-Fi: listening (Windows: no reason codes)")
    );
    shown(|s| s.wifi = None);
}
