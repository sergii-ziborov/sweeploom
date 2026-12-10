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
fn the_stub_has_no_card_no_text_and_no_status() {
    let a = alert("app.spike", Severity::Low, AlertState::New);
    assert!(!has_card(&a) && text("app.spike").is_none());
    assert!(status(&Watch::inert(), "net.wifi_deauth").is_none());
}
