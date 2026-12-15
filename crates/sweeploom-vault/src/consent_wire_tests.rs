use super::*;
use crate::{ControlOutcome, ControlRow, decode_ok, decode_rows, encode_ok, encode_rows};

const BINDING: &str = "0123456789abcdef0123456789abcdef0123456789abcdef0123456789abcdef";

fn row() -> Pending {
    Pending {
        id: "0123456789abcdef".to_owned(),
        op: "token".to_owned(),
        name: "github".to_owned(),
        detail: "reveal token github".to_owned(),
        binding: BINDING.to_owned(),
        ..Pending::default()
    }
}

fn passkey() -> Pending {
    Pending {
        op: "passkey".to_owned(),
        rp_id: Some("chatgpt.com".to_owned()),
        user_name: Some("ada".to_owned()),
        ..row()
    }
}

#[test]
fn requests_round_trip() {
    for consent in [
        ControlRequest::Consent(row()),
        ControlRequest::Consent(passkey()),
    ] {
        let line = consent.encode();
        assert!(line.starts_with("{\"v\":1,\"op\":\"consent\""), "{}", *line);
        assert!(line.contains(BINDING), "{}", *line);
        assert_eq!(ControlRequest::decode(&line).unwrap(), consent);
    }
    let approve = ControlRequest::Approve {
        id: "ab".to_owned(),
        passphrase: Zeroizing::new("pass \"quoted\"".to_owned()),
    };
    assert_eq!(ControlRequest::decode(&approve.encode()).unwrap(), approve);
    let deny = ControlRequest::Deny {
        id: "ab".to_owned(),
    };
    assert_eq!(
        deny.encode().as_str(),
        "{\"v\":1,\"op\":\"deny\",\"id\":\"ab\"}"
    );
    assert_eq!(ControlRequest::decode(&deny.encode()).unwrap(), deny);
    let show = ControlRequest::Show {
        id: "ab".to_owned(),
    };
    assert_eq!(ControlRequest::decode(&show.encode()).unwrap(), show);
    assert_eq!(
        ControlRequest::List.encode().as_str(),
        "{\"v\":1,\"op\":\"list\"}"
    );
    assert_eq!(
        ControlRequest::decode("{\"v\":1,\"op\":\"list\"}").unwrap(),
        ControlRequest::List
    );
}

fn consent_line(extra: &str) -> String {
    format!(
        "{{\"v\":1,\"op\":\"consent\",\"id\":\"ab\",\"name\":\"n\",\"detail\":\"d\",\"binding\":\"{BINDING}\",{extra}}}"
    )
}

#[test]
fn malformed_or_unexpected_requests_are_refused() {
    let refused = [
        "",
        "not json",
        "{\"v\":1,\"op\":\"deny\"}",
        "{\"v\":2,\"op\":\"deny\",\"id\":\"ab\"}",
        "{\"v\":1,\"op\":\"deny\",\"id\":\"../x\"}",
        "{\"v\":1,\"op\":\"deny\",\"id\":\"ab\",\"extra\":1}",
        "{\"v\":1,\"op\":\"approve\",\"id\":\"ab\"}",
        "{\"v\":1,\"op\":\"deny\",\"id\":\"ab\",\"passphrase\":\"p\"}",
        "{\"v\":1,\"op\":\"show\",\"id\":\"ab\",\"name\":\"n\"}",
        "{\"v\":1,\"op\":\"show\"}",
        "{\"v\":1,\"op\":\"list\",\"id\":\"ab\"}",
        "{\"v\":1,\"op\":\"decision\",\"id\":\"ab\"}",
        "{\"v\":1,\"op\":\"approve\",\"id\":\"ab\",\"passphrase\":\"p\",\"kind\":\"token\"}",
        "{\"v\":1,\"op\":\"consent\",\"id\":\"ab\",\"kind\":\"token\",\"name\":\"n\",\"detail\":\"d\"}",
    ];
    for line in refused {
        assert!(ControlRequest::decode(line).is_err(), "{line}");
    }
    let consents = [
        consent_line("\"kind\":\"shell\""),
        consent_line("\"kind\":\"token\",\"rp_id\":\"chatgpt.com\""),
        consent_line("\"kind\":\"passkey\""),
        consent_line("\"kind\":\"passkey\",\"rp_id\":\"chatgpt.com\""),
        consent_line("\"kind\":\"passkey\",\"rp_id\":\"x for evil.com\",\"user_name\":\"a\""),
        consent_line("\"kind\":\"passkey\",\"rp_id\":\"chatgpt.com\",\"user_name\":\"a\\nb\""),
        consent_line("\"kind\":\"token\",\"binding\":\"short\""),
    ];
    for line in &consents {
        assert!(ControlRequest::decode(line).is_err(), "{line}");
    }
    let good = consent_line("\"kind\":\"passkey\",\"rp_id\":\"chatgpt.com\",\"user_name\":\"a\"");
    assert!(ControlRequest::decode(&good).is_ok(), "{good}");
    let short = consent_line("\"kind\":\"token\"").replace(BINDING, &BINDING[..62]);
    assert!(ControlRequest::decode(&short).is_err());
    let long = consent_line("\"kind\":\"token\"")
        .replace("\"n\"", &format!("\"{}\"", "n".repeat(MAX_NAME + 1)));
    assert!(ControlRequest::decode(&long).is_err());
}

#[test]
fn answers_round_trip_and_only_approved_is_ok() {
    for outcome in [
        ControlOutcome::Approved,
        ControlOutcome::Denied,
        ControlOutcome::Timeout,
    ] {
        assert_eq!(ControlOutcome::decode(&outcome.encode()).unwrap(), outcome);
    }
    assert_eq!(
        ControlOutcome::Approved.encode(),
        "{\"v\":1,\"result\":\"approved\"}"
    );
    assert!(ControlOutcome::Approved.into_result().is_ok());
    assert!(matches!(
        ControlOutcome::Denied.into_result(),
        Err(Error::Denied)
    ));
    assert!(matches!(
        ControlOutcome::Timeout.into_result(),
        Err(Error::Timeout)
    ));
    for line in [
        "approved",
        "{\"v\":1,\"result\":\"yes\"}",
        "{\"v\":1,\"ok\":true}",
        "{\"v\":1,\"result\":\"approved\",\"rows\":[]}",
    ] {
        assert!(ControlOutcome::decode(line).is_err(), "{line}");
    }
    assert!(decode_ok(&encode_ok(true)).unwrap());
    assert!(!decode_ok(&encode_ok(false)).unwrap());
    assert!(decode_ok("{\"v\":1,\"result\":\"approved\"}").is_err());
    assert!(decode_ok("{\"v\":1,\"rows\":[]}").is_err());
}

#[test]
fn rows_round_trip_and_a_bad_row_fails_the_answer() {
    let shown = ControlRow {
        id: "ab".to_owned(),
        op: "passkey".to_owned(),
        name: "gpt".to_owned(),
        rp_id: Some("chatgpt.com".to_owned()),
        user_name: Some("ada".to_owned()),
        process: Some("sweeploom.exe (pid 9)".to_owned()),
        age_s: 4,
    };
    let line = encode_rows(std::slice::from_ref(&shown));
    assert_eq!(decode_rows(&line).unwrap(), vec![shown.clone()]);
    assert_eq!(decode_rows(&encode_rows(&[])).unwrap(), Vec::new());
    assert!(decode_rows(&encode_ok(true)).is_err());
    let bad_rows = [
        ControlRow {
            name: "a\u{202e}b".to_owned(),
            ..shown.clone()
        },
        ControlRow {
            rp_id: Some("x for evil.com".to_owned()),
            ..shown.clone()
        },
        ControlRow {
            op: "shell".to_owned(),
            ..shown.clone()
        },
        ControlRow {
            id: "../x".to_owned(),
            ..shown
        },
    ];
    for row in bad_rows {
        let line = encode_rows(std::slice::from_ref(&row));
        assert!(decode_rows(&line).is_err(), "{row:?}");
    }
    assert!(decode_rows("{\"v\":1,\"rows\":[{\"id\":\"ab\",\"op\":\"token\",\"name\":\"n\",\"age_s\":1,\"x\":1}]}").is_err());
}
