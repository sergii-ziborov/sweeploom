//! The shapes of `net.wifi_deauth` through the crate's scripted sequences (C.2 Wi-Fi 8).

use std::collections::HashSet;
use std::time::{Duration, SystemTime};

use sweeploom_watchos::wifi::fake::{self, AP, IFACE};
use sweeploom_watchos::wifi::{Backend, Event, Frame, Mac, Pmf, Security, Ssid, Stamped, Status};

use super::super::{Source, WifiWatch};
use crate::watch::finding::Finding;
use crate::watch::types::Severity;

fn base() -> SystemTime {
    SystemTime::UNIX_EPOCH + Duration::from_secs(1_800_000_000)
}

fn listening(backend: Backend) -> Stamped {
    Stamped {
        at: base(),
        event: Event::Status(Status::Listening(backend)),
    }
}

fn run(backend: Backend, events: Vec<Stamped>) -> Vec<(Finding, super::super::WifiFacts)> {
    let mut list = vec![listening(backend)];
    list.extend(events);
    let mut wifi = WifiWatch::new(Source::Fake(list));
    wifi.set_enabled(true, None, Default::default());
    wifi.poll(base() + Duration::from_secs(100_000), &HashSet::new())
}

fn at(secs: u64, event: Event) -> Stamped {
    Stamped {
        at: base() + Duration::from_secs(secs),
        event,
    }
}

fn connected(secs: u64, bssid: Mac, security: Security, pmf: Pmf) -> Stamped {
    at(
        secs,
        Event::Connected {
            iface: IFACE.to_owned(),
            ssid: Some(Ssid(b"HomeNet".to_vec())),
            bssid: Some(bssid),
            security,
            pmf,
        },
    )
}

fn ap_drop(secs: u64, reason: u16) -> Stamped {
    at(
        secs,
        Event::Disconnected {
            iface: IFACE.to_owned(),
            bssid: Some(AP),
            by_ap: Some(true),
            reason: Some(reason),
            os_code: None,
            os_text: None,
        },
    )
}

fn no_claims(found: &[(Finding, super::super::WifiFacts)]) {
    for (f, _) in found {
        let all = format!("{} {}", f.title, f.text).to_lowercase();
        assert!(
            !all.contains("confirmed") && !all.contains("attack detected"),
            "{all}"
        );
    }
}

#[test]
fn windows_drops_with_a_good_signal_are_a_possible_attack() {
    let found = run(Backend::WindowsWlan, fake::win_drops(base()));
    assert_eq!(found.len(), 1, "{found:?}");
    let (f, facts) = &found[0];
    assert_eq!((f.rule, f.severity), ("net.wifi_deauth", Severity::Medium));
    assert_eq!(
        f.title,
        "Wi-Fi 'HomeNet' dropped 3 times in 6 min with a good signal"
    );
    assert!(f.text.contains("possible") && f.text.contains(super::super::report::WINDOWS));
    assert_eq!(f.target, "HomeNet#drops");
    assert_eq!(f.actor.name, "Wi-Fi 'HomeNet'");
    assert!(f.actor_key.starts_with("wifi:"));
    assert_eq!(facts.disconnects.len(), 3);
    assert!(f.blind.contains(&crate::watch::finding::BLIND_REASON));
    no_claims(&found);
}

#[test]
fn quiet_disconnects_raise_nothing() {
    for events in [fake::sleep_ok(base()), fake::roam_ok(base())] {
        assert!(run(Backend::WindowsWlan, events).is_empty());
    }
    let two = fake::win_drops(base()).into_iter().take(7).collect();
    assert!(
        run(Backend::WindowsWlan, two).is_empty(),
        "two drops are below the count"
    );
}

#[test]
fn linux_frames_are_facts_and_pmf_off_with_reason_7_is_high() {
    let found = run(Backend::LinuxNl80211, fake::linux_frames(base()));
    let targets: Vec<&str> = found.iter().map(|f| f.0.target.as_str()).collect();
    assert_eq!(
        targets,
        ["HomeNet#nopmf", "HomeNet#frames"],
        "the note comes at the third join"
    );
    let (f, _) = &found[1];
    assert_eq!(f.severity, Severity::High);
    assert!(f.title.starts_with("Deauthentication frames from 02:00:00:00:00:01 disconnected this computer 3 times in 4 min (reason 7: Class 3"), "{}", f.title);
    assert!(f.text.contains("likely") && f.text.contains("frames detected"));
    no_claims(&found);
    let capable = vec![
        connected(0, AP, Security::Wpa2Personal, Pmf::Capable),
        ap_drop(60, 7),
        ap_drop(120, 7),
        ap_drop(180, 7),
    ];
    let found = run(Backend::LinuxNl80211, capable);
    assert_eq!(
        found.iter().map(|f| f.0.severity).collect::<Vec<_>>(),
        [Severity::Medium]
    );
}

#[test]
fn reason_3_counts_half_and_unprotected_frames_are_high() {
    let mut half = vec![connected(0, AP, Security::Wpa2Personal, Pmf::Capable)];
    half.extend([60, 120, 180, 240, 300].map(|s| ap_drop(s, 3)));
    assert!(
        run(Backend::LinuxNl80211, half.clone()).is_empty(),
        "five half drops make 2.5"
    );
    half.push(ap_drop(360, 3));
    let found = run(Backend::LinuxNl80211, half);
    assert_eq!(found.len(), 1, "six make 3");
    assert!(
        found[0].0.title.contains("6 times in 5 min"),
        "{}",
        found[0].0.title
    );
    let found = run(Backend::LinuxNl80211, fake::linux_unprot(base()));
    assert_eq!(found.len(), 1);
    let (f, _) = &found[0];
    assert_eq!(f.severity, Severity::High);
    assert_eq!(
        f.title,
        "Unprotected deauthentication frames claiming to be from 02:00:00:00:00:01 were rejected (3 in 1 min)"
    );
    assert!(f.text.contains("likely"));
    let frame = |s| {
        at(
            s,
            Event::Mgmt {
                iface: IFACE.to_owned(),
                frame: Frame::Deauth,
                sa: AP,
                da: Mac([0xff; 6]),
                bssid: AP,
                reason: Some(7),
                protected: false,
                unprotected_dropped: false,
                monitor: true,
            },
        )
    };
    let mut flood = vec![connected(0, AP, Security::Wpa2Personal, Pmf::Off)];
    flood.extend((0..20).map(|_| frame(30)));
    let found = run(Backend::LinuxNl80211Monitor, flood);
    assert!(
        found
            .iter()
            .any(|f| f.0.target.ends_with("#monitor") && f.0.severity == Severity::High)
    );
}

#[test]
fn a_twin_after_a_forced_drop_is_high_for_a_downgrade_and_medium_for_a_new_access_point() {
    let found = run(Backend::MacCoreWlan, fake::mac_twin(base()));
    let (f, facts) = found
        .iter()
        .find(|f| f.0.target.ends_with("#twin"))
        .expect("a twin");
    assert_eq!(f.severity, Severity::High);
    assert!(
        f.title.contains("with weaker security (WPA3"),
        "{}",
        f.title
    );
    assert!(f.text.contains("locally administered"));
    assert_eq!(facts.bssid_after.as_deref(), Some("06:00:00:00:00:77"));
    no_claims(&found);
    let other = Mac([0x00, 0x1a, 0, 0, 0, 9]);
    let mut events: Vec<Stamped> = (0..3)
        .map(|n| connected(n * 3_600, AP, Security::Wpa2Personal, Pmf::Capable))
        .collect();
    events.push(ap_drop(11_000, 7));
    events.push(connected(
        11_030,
        other,
        Security::Wpa2Personal,
        Pmf::Capable,
    ));
    let found = run(Backend::LinuxNl80211, events);
    let twin = found
        .iter()
        .find(|f| f.0.target.ends_with("#twin"))
        .expect("a twin");
    assert_eq!(twin.0.severity, Severity::Medium);
    assert!(
        twin.0
            .title
            .ends_with("through an access point it never used before")
    );
}

#[test]
fn hidden_names_still_catch_a_downgrade_and_nopmf_is_noted_once() {
    let hidden = |secs, bssid: Option<Mac>, security| {
        at(
            secs,
            Event::Connected {
                iface: IFACE.to_owned(),
                ssid: None,
                bssid,
                security,
                pmf: Pmf::Unknown,
            },
        )
    };
    let mut events = vec![
        hidden(0, None, Security::Wpa3Personal),
        hidden(
            3_600,
            Some(Mac([0x06, 0, 0, 0, 0, 1])),
            Security::Wpa3Personal,
        ),
    ];
    events.push(at(
        7_200,
        Event::Disconnected {
            iface: IFACE.to_owned(),
            bssid: None,
            by_ap: None,
            reason: None,
            os_code: Some(229_387),
            os_text: None,
        },
    ));
    events.push(hidden(
        7_220,
        Some(Mac([0x06, 0, 0, 0, 0, 2])),
        Security::Wpa2Personal,
    ));
    let found = run(Backend::WindowsWlan, events);
    assert_eq!(found.len(), 1, "{found:?}");
    assert!(
        found[0]
            .0
            .title
            .contains("'this network' with weaker security")
    );
    assert!(
        found[0]
            .0
            .blind
            .contains(&crate::watch::finding::BLIND_NAMES)
    );
    let joins: Vec<Stamped> = (0..5)
        .map(|n| connected(n * 3_600, AP, Security::Wpa2Personal, Pmf::Off))
        .collect();
    let found = run(Backend::LinuxNl80211, joins);
    assert_eq!(found.len(), 1);
    assert_eq!(
        (found[0].0.severity, found[0].0.target.as_str()),
        (Severity::Low, "HomeNet#nopmf")
    );
}
