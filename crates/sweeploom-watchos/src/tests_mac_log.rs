//! `log stream --style ndjson` lines in the shape macOS prints (synthesized; real lines are Q5).

use super::*;

fn line(subsystem: &str, message: &str) -> String {
    format!(
        "{{\"traceID\":1,\"eventMessage\":\"{message}\",\"eventType\":\"logEvent\",\"subsystem\":\"{subsystem}\",\
         \"processImagePath\":\"/usr/libexec/airportd\",\"timestamp\":\"2026-12-11 10:00:00.000000+0200\"}}"
    )
}

#[test]
fn a_deauth_with_a_reason_and_an_address() {
    let text = line(
        "com.apple.wifi",
        "Received deauth from 02:00:00:00:00:01, reason 7",
    );
    let hit = parse(&text).expect("a deauth line");
    assert_eq!(hit.frame, Frame::Deauth);
    assert_eq!(hit.reason, Some(7));
    assert_eq!(hit.mac, Some(Mac([2, 0, 0, 0, 0, 1])));
}

#[test]
fn a_disassoc_with_a_reason_code_and_a_private_address() {
    let text = line(
        "com.apple.wifi.wifid",
        "Disassociated from <private>, reason code: 8 (leaving)",
    );
    let hit = parse(&text).expect("a disassoc line");
    assert_eq!(
        (hit.frame, hit.reason, hit.mac),
        (Frame::Disassoc, Some(8), None)
    );
    let eq = line("com.apple.wifi", "DEAUTH_IND reasonCode=15 bssid=<private>");
    assert_eq!(
        parse(&eq).map(|h| (h.frame, h.reason)),
        Some((Frame::Deauth, Some(15)))
    );
}

#[test]
fn no_reason_and_noise() {
    let bare = line("com.apple.wifi", "deauthenticating: link down");
    assert_eq!(parse(&bare).map(|h| h.reason), Some(None));
    let reasonless = line("com.apple.wifi", "disassoc requested, reason unknown");
    assert_eq!(parse(&reasonless).map(|h| h.reason), Some(None));
    assert_eq!(
        parse(&line("com.apple.wifi", "Scan finished: 12 networks")),
        None
    );
    assert_eq!(parse("not json"), None);
    assert_eq!(
        parse("{\"eventMessage\":\"deauth reason 3"),
        None,
        "an unterminated string"
    );
    let escaped = line("com.apple.wifi", "deauth \\\"x\\\"\\nreason: 4");
    assert_eq!(parse(&escaped).map(|h| h.reason), Some(Some(4)));
    let long = line(
        "com.apple.wifi",
        "deauth from 02:00:00:00:00:01:ff reason 2",
    );
    assert_eq!(
        parse(&long).and_then(|h| h.mac),
        None,
        "not a six-byte address"
    );
}

#[test]
fn the_predicate_and_refusals() {
    assert!(PREDICATE.contains("deauth") && PREDICATE.contains("disassoc"));
    assert!(refused("log: Must be admin to run 'stream' command"));
    assert!(!refused(""));
    assert_eq!(json_str("{\"a\" : \"b\"}", "a").as_deref(), Some("b"));
}
