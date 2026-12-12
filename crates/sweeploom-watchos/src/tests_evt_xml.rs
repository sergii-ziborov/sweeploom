//! Recorded WLAN-AutoConfig events (this machine, `Get-WinEvent ... ToXml()`), with the network
//! name replaced by `HomeNet`, the computer by `demo-pc` and the interface GUID zeroed.

use super::super::tests_fixtures::dir;
use super::*;

fn fixture(name: &str) -> String {
    std::fs::read_to_string(dir().join(name)).unwrap_or_else(|e| panic!("{name}: {e}"))
}

#[test]
fn a_connect_event_gives_the_network_and_its_security() {
    let facts = parse(&fixture("8001.xml")).expect("an event");
    assert_eq!(facts.id, 8001);
    assert_eq!(facts.ssid.as_deref(), Some("HomeNet"));
    assert_eq!(facts.auth.as_deref(), Some("WPA2-Personal"));
    assert_eq!(facts.cipher.as_deref(), Some("AES-CCMP"));
    let Some(Event::Connected {
        iface,
        ssid,
        security,
        pmf,
        ..
    }) = event(&facts)
    else {
        panic!("connected expected");
    };
    assert_eq!(iface, "Intel(R) Wi-Fi 6E AX211 160MHz");
    assert_eq!(ssid, Some(Ssid(b"HomeNet".to_vec())));
    assert_eq!((security, pmf), (Security::Wpa2Personal, Pmf::Unknown));
}

#[test]
fn disconnect_events_give_the_windows_code_and_text() {
    let driver = parse(&fixture("8003_driver.xml")).expect("an event");
    assert_eq!((driver.id, driver.reason_code), (8003, Some(0)));
    assert_eq!(
        driver.reason.as_deref(),
        Some("The network is disconnected by the driver.")
    );
    assert_eq!(driver.connection.as_deref(), Some("0x11"));
    let policy = parse(&fixture("8003_policy.xml")).expect("an event");
    assert_eq!(policy.reason_code, Some(5));
    assert!(
        policy
            .reason
            .as_deref()
            .is_some_and(|r| r.contains("policy"))
    );
    let Some(Event::Disconnected {
        os_code,
        os_text,
        by_ap,
        reason,
        ..
    }) = event(&policy)
    else {
        panic!("disconnected expected");
    };
    assert_eq!((os_code, by_ap, reason), (Some(5), None, None));
    assert!(os_text.is_some_and(|t| t.contains("auto connect")));
}

#[test]
fn escapes_quotes_and_other_events() {
    let xml = "<Event><System><EventID Qualifiers=\"0\">8003</EventID></System><EventData>\
        <Data Name=\"InterfaceDescription\">Wi-Fi &amp; more</Data><Data Name=\"Reason\">a &lt;b&gt;</Data>\
        <Data Name=\"SSID\"></Data></EventData></Event>";
    let facts = parse(xml).expect("an event");
    assert_eq!(facts.id, 8003);
    assert_eq!(facts.iface.as_deref(), Some("Wi-Fi & more"));
    assert_eq!(facts.reason.as_deref(), Some("a <b>"));
    assert_eq!(facts.ssid, None, "empty is absent");
    let other = Facts {
        id: 11001,
        iface: Some("x".into()),
        ..Facts::default()
    };
    assert_eq!(event(&other), None, "11001 frame protection is ignored");
    assert_eq!(parse("<Event/>"), None);
    assert_eq!(security_of("WPA3-Personal"), Security::Wpa3Personal);
    assert_eq!(
        security_of("WPA3-Enterprise 192 Bits"),
        Security::Wpa3Enterprise
    );
    assert_eq!(security_of("WPA2-Enterprise"), Security::Wpa2Enterprise);
    assert_eq!(security_of("Open"), Security::Open);
    assert_eq!(security_of("OWE"), Security::Owe);
}
