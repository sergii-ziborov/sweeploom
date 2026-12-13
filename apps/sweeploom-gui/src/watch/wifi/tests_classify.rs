//! One cause per disconnect, through the crate's scripted sequences and small hand-made ones.

use std::time::{Duration, SystemTime};

use std::collections::HashSet;
use sweeploom_watchos::wifi::fake::{self, AP, IFACE, OWN};

use sweeploom_watchos::wifi::{Event, Frame, Stamped, Status};

use super::*;

fn base() -> SystemTime {
    SystemTime::UNIX_EPOCH + Duration::from_secs(1_800_000_000)
}

fn at(secs: u64, event: Event) -> Stamped {
    Stamped {
        at: base() + Duration::from_secs(secs),
        event,
    }
}

fn causes(events: &[Stamped], backend: Option<Backend>) -> Vec<Cause> {
    let mut cls = Classifier {
        backend,
        ..Classifier::default()
    };
    let mut out = Vec::new();
    for event in events {
        out.extend(cls.feed(event));
    }
    out.extend(cls.settle(base() + Duration::from_secs(100_000)));
    out.into_iter()
        .filter_map(|o| match o {
            Out::Gone(_, cause) => Some(cause),
            _ => None,
        })
        .collect()
}

fn gone(os_code: Option<u32>, by_ap: Option<bool>, reason: Option<u16>) -> Event {
    Event::Disconnected {
        iface: IFACE.to_owned(),
        bssid: Some(AP),
        by_ap,
        reason,
        os_code,
        os_text: None,
    }
}

#[test]
fn sleep_roam_and_scripted_drops_get_their_causes() {
    assert_eq!(causes(&fake::sleep_ok(base()), None), [Cause::Local]);
    assert_eq!(causes(&fake::roam_ok(base()), None), [Cause::Roam]);
    let win = Some(Backend::WindowsWlan);
    assert_eq!(
        causes(&fake::win_drops(base()), win),
        [Cause::Unexplained; 3]
    );
    let linux = Some(Backend::LinuxNl80211);
    assert_eq!(
        causes(&fake::linux_frames(base()), linux),
        [Cause::ApFrames; 4]
    );
    assert_eq!(causes(&fake::mac_twin(base()), None), [Cause::Unexplained]);
}

#[test]
fn local_signs_win_over_everything_else() {
    let win = Some(Backend::WindowsWlan);
    let first = [
        at(
            0,
            Event::Disconnecting {
                iface: IFACE.to_owned(),
            },
        ),
        at(1, gone(Some(0), None, None)),
    ];
    assert_eq!(causes(&first, win), [Cause::Local], "Windows started it");
    let after = [
        at(0, gone(Some(229_387), None, None)),
        at(
            1,
            Event::Disconnecting {
                iface: IFACE.to_owned(),
            },
        ),
    ];
    assert_eq!(
        causes(&after, win),
        [Cause::Unexplained],
        "disconnecting after the drop says nothing"
    );
    assert_eq!(
        causes(&[at(0, gone(Some(163_844), None, None))], win),
        [Cause::Local],
        "user denied"
    );
    let policy = Event::Disconnected {
        iface: IFACE.to_owned(),
        bssid: None,
        by_ap: None,
        reason: None,
        os_code: Some(5),
        os_text: Some("The network is disconnected because of a group policy".to_owned()),
    };
    assert_eq!(causes(&[at(0, policy)], win), [Cause::Local]);
    let radio = [
        at(
            0,
            Event::Radio {
                iface: IFACE.to_owned(),
                on: false,
            },
        ),
        at(3, gone(None, None, None)),
    ];
    assert_eq!(causes(&radio, win), [Cause::Local]);
    assert_eq!(
        causes(&[at(0, gone(None, Some(false), Some(3)))], None),
        [Cause::Local]
    );
    let own = Event::Mgmt {
        iface: IFACE.to_owned(),
        frame: Frame::Deauth,
        sa: OWN,
        da: AP,
        bssid: AP,
        reason: Some(3),
        protected: false,
        unprotected_dropped: false,
        monitor: false,
    };
    let sent = [
        at(
            0,
            Event::Own {
                iface: IFACE.to_owned(),
                mac: OWN,
            },
        ),
        at(1, own),
        at(1, gone(None, None, None)),
    ];
    assert_eq!(
        causes(&sent, None),
        [Cause::Local],
        "this computer sent the frame"
    );
}

#[test]
fn weak_signal_counts_except_on_linux_and_the_log_copy_merges() {
    let weak = [
        at(
            0,
            Event::Signal {
                iface: IFACE.to_owned(),
                quality: 12,
            },
        ),
        at(10, gone(Some(229_387), None, None)),
    ];
    assert_eq!(
        causes(&weak, Some(Backend::WindowsWlan)),
        [Cause::WeakSignal]
    );
    let old = [
        at(
            0,
            Event::Signal {
                iface: IFACE.to_owned(),
                quality: 12,
            },
        ),
        at(60, gone(Some(229_387), None, None)),
    ];
    assert_eq!(
        causes(&old, Some(Backend::WindowsWlan)),
        [Cause::WeakSignal],
        "Windows tells the quality only when it changes: the last reading holds"
    );
    assert_eq!(causes(&old, None), [Cause::Unexplained], "a stale reading");
    let linux = [
        at(
            0,
            Event::Signal {
                iface: IFACE.to_owned(),
                quality: 12,
            },
        ),
        at(10, gone(None, Some(true), Some(7))),
    ];
    assert_eq!(
        causes(&linux, Some(Backend::LinuxNl80211)),
        [Cause::ApFrames]
    );
    let twice = [
        at(0, gone(Some(229_387), None, None)),
        at(2, gone(Some(0), None, None)),
    ];
    assert_eq!(
        causes(&twice, Some(Backend::WindowsWlan)).len(),
        1,
        "wlanapi and the 8003 copy are one drop"
    );
    let apart = [
        at(0, gone(Some(229_387), None, None)),
        at(20, gone(Some(229_387), None, None)),
    ];
    assert_eq!(causes(&apart, Some(Backend::WindowsWlan)).len(), 2);
}

#[test]
fn a_mac_log_line_after_the_drop_names_the_access_point() {
    let line = Event::Mgmt {
        iface: "Wi-Fi".to_owned(),
        frame: Frame::Disassoc,
        sa: AP,
        da: sweeploom_watchos::wifi::Mac([0; 6]),
        bssid: AP,
        reason: Some(8),
        protected: false,
        unprotected_dropped: false,
        monitor: false,
    };
    let mut cls = Classifier {
        backend: Some(Backend::MacCoreWlanLog),
        ..Classifier::default()
    };
    let mut out = cls.feed(&at(
        0,
        Event::Disconnected {
            iface: "Wi-Fi".to_owned(),
            bssid: Some(AP),
            by_ap: None,
            reason: None,
            os_code: None,
            os_text: None,
        },
    ));
    out.extend(cls.feed(&at(2, line)));
    out.extend(cls.settle(base() + Duration::from_secs(10)));
    let gone = out.iter().find_map(|o| match o {
        Out::Gone(g, c) => Some((g.reason, g.frames, *c)),
        _ => None,
    });
    assert_eq!(gone, Some((Some(8), 1, Cause::ApFrames)));
}

#[test]
fn a_muted_rule_says_nothing_and_off_stops_the_source() {
    let mut list = vec![Stamped {
        at: base(),
        event: Event::Status(Status::Listening(Backend::WindowsWlan)),
    }];
    list.extend(fake::win_drops(base()));
    let mut wifi = super::super::WifiWatch::new(super::super::Source::Fake(list));
    wifi.set_enabled(true, None, Default::default());
    let off: HashSet<&'static str> = ["net.wifi_deauth"].into();
    assert!(
        wifi.poll(base() + Duration::from_secs(100_000), &off)
            .is_empty()
    );
    assert_eq!(
        wifi.status(),
        Some(&Status::Listening(Backend::WindowsWlan))
    );
    wifi.set_enabled(false, None, Default::default());
    assert!(!wifi.is_enabled());
    assert!(wifi.poll(base(), &HashSet::new()).is_empty());
}

#[test]
fn a_policy_code_in_the_log_is_local_even_after_the_driver_spoke_first() {
    let win = Some(Backend::WindowsWlan);
    let log = Event::Disconnected {
        iface: IFACE.to_owned(),
        bssid: None,
        by_ap: None,
        reason: None,
        os_code: Some(5),
        os_text: Some("Die Richtlinie hat die automatische Verbindung deaktiviert".to_owned()),
    };
    let events = [at(0, gone(Some(229_387), None, None)), at(1, log)];
    assert_eq!(causes(&events, win), [Cause::Local]);
    assert_eq!(
        causes(&[at(0, gone(Some(229_387), None, None))], win),
        [Cause::Unexplained]
    );
}
