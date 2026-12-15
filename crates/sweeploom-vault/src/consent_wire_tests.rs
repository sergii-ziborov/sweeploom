use super::*;

fn row() -> Pending {
    Pending {
        id: "0123456789abcdef".to_owned(),
        op: "token".to_owned(),
        name: "github".to_owned(),
        detail: "reveal token github".to_owned(),
    }
}

#[test]
fn requests_round_trip() {
    let consent = ControlRequest::Consent(row());
    let line = consent.encode();
    assert!(line.starts_with("{\"v\":1,\"op\":\"consent\""), "{}", *line);
    assert_eq!(ControlRequest::decode(&line).unwrap(), consent);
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
        "{\"v\":1,\"op\":\"consent\",\"id\":\"ab\",\"kind\":\"shell\",\"name\":\"n\",\"detail\":\"d\"}",
        "{\"v\":1,\"op\":\"consent\",\"id\":\"ab\",\"kind\":\"token\",\"name\":\"n\"}",
        "{\"v\":1,\"op\":\"decision\",\"id\":\"ab\"}",
        "{\"v\":1,\"op\":\"approve\",\"id\":\"ab\",\"passphrase\":\"p\",\"kind\":\"token\"}",
    ];
    for line in refused {
        assert!(ControlRequest::decode(line).is_err(), "{line}");
    }
    let long = format!(
        "{{\"v\":1,\"op\":\"consent\",\"id\":\"ab\",\"kind\":\"token\",\"name\":\"{}\",\"detail\":\"d\"}}",
        "n".repeat(MAX_NAME + 1)
    );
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
    ] {
        assert!(ControlOutcome::decode(line).is_err(), "{line}");
    }
    assert!(decode_ok(&encode_ok(true)).unwrap());
    assert!(!decode_ok(&encode_ok(false)).unwrap());
    assert!(decode_ok("{\"v\":1,\"result\":\"approved\"}").is_err());
}
