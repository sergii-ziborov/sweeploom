//! WLAN notification sequences in the order seen on this machine (connect: associating,
//! associated, connected, connection complete; disconnect with MSM before ACM, and ACM first).

use super::*;

const IFACE: &str = "Intel(R) Wi-Fi 6E AX211 160MHz";
const AP: [u8; 6] = [0x02, 0, 0, 0, 0, 0x01];

fn raw(source: u32, code: u32) -> RawWlan {
    RawWlan {
        source,
        code,
        iface: IFACE.to_owned(),
        ssid: Some(b"HomeNet".to_vec()),
        ..RawWlan::default()
    }
}

fn connect(mapper: &mut Mapper) -> Vec<Event> {
    let mut out = Vec::new();
    for (source, code) in [
        (SOURCE_MSM, 1),
        (SOURCE_MSM, msm::ASSOCIATED),
        (SOURCE_MSM, msm::CONNECTED),
    ] {
        out.extend(mapper.map(&RawWlan {
            bssid: Some(AP),
            ..raw(source, code)
        }));
    }
    out.extend(mapper.map(&raw(SOURCE_ACM, acm::CONNECTION_COMPLETE)));
    out
}

#[test]
fn a_connect_gives_one_connected_with_the_access_point() {
    let mut mapper = Mapper::default();
    let events = connect(&mut mapper);
    assert_eq!(events.len(), 1, "{events:?}");
    let Event::Connected {
        ssid,
        bssid,
        security,
        ..
    } = &events[0]
    else {
        panic!("connected expected");
    };
    assert_eq!(
        (ssid.clone(), *bssid),
        (Some(Ssid(b"HomeNet".to_vec())), Some(Mac(AP)))
    );
    assert_eq!(*security, Security::Unknown, "the backend refines it");
    let failed = RawWlan {
        reason: reason::DRIVER_DISCONNECTED,
        ..raw(SOURCE_ACM, acm::CONNECTION_COMPLETE)
    };
    assert!(
        mapper.map(&failed).is_empty(),
        "a failed connect is not a join"
    );
}

#[test]
fn msm_before_acm_is_a_drop_under_windows_with_the_msm_reason() {
    let mut mapper = Mapper::default();
    connect(&mut mapper);
    let msm = RawWlan {
        bssid: Some(AP),
        reason: reason::DRIVER_DISCONNECTED,
        ..raw(SOURCE_MSM, msm::DISASSOCIATING)
    };
    let first = mapper.map(&msm);
    assert_eq!(
        first,
        [Event::Disconnected {
            iface: IFACE.to_owned(),
            bssid: Some(Mac(AP)),
            by_ap: None,
            reason: None,
            os_code: Some(reason::DRIVER_DISCONNECTED),
            os_text: None,
        }]
    );
    assert!(
        mapper.map(&raw(SOURCE_MSM, msm::DISCONNECTED)).is_empty(),
        "told once"
    );
    assert_eq!(
        mapper.map(&raw(SOURCE_ACM, acm::DISCONNECTING)),
        [Event::Disconnecting {
            iface: IFACE.to_owned()
        }]
    );
    assert!(mapper.map(&raw(SOURCE_ACM, acm::DISCONNECTED)).is_empty());
}

#[test]
fn acm_first_is_started_by_windows_and_says_so_first() {
    let mut mapper = Mapper::default();
    connect(&mut mapper);
    let mut events = mapper.map(&raw(SOURCE_ACM, acm::DISCONNECTING));
    let denied = RawWlan {
        reason: reason::USER_DENIED,
        ..raw(SOURCE_MSM, msm::DISCONNECTED)
    };
    events.extend(mapper.map(&denied));
    events.extend(mapper.map(&raw(SOURCE_ACM, acm::DISCONNECTED)));
    assert_eq!(events.len(), 2, "{events:?}");
    assert!(matches!(events[0], Event::Disconnecting { .. }));
    assert!(matches!(
        events[1],
        Event::Disconnected {
            os_code: Some(reason::USER_DENIED),
            ..
        }
    ));
}

#[test]
fn an_acm_only_disconnect_still_counts_and_roam_signal_radio_map() {
    let mut mapper = Mapper::default();
    connect(&mut mapper);
    let policy = RawWlan {
        reason: reason::AUTO_CONNECTION_NOT_ALLOWED,
        ..raw(SOURCE_ACM, acm::DISCONNECTED)
    };
    let events = mapper.map(&policy);
    assert!(matches!(
        events[..],
        [Event::Disconnected {
            os_code: Some(reason::AUTO_CONNECTION_NOT_ALLOWED),
            ..
        }]
    ));
    let start = mapper.map(&raw(SOURCE_MSM, msm::ROAMING_START));
    assert!(matches!(
        start[..],
        [Event::Roam {
            start: true,
            bssid: None,
            ..
        }]
    ));
    let end = mapper.map(&RawWlan {
        bssid: Some(AP),
        ..raw(SOURCE_MSM, msm::ROAMING_END)
    });
    assert!(matches!(
        end[..],
        [Event::Roam {
            start: false,
            bssid: Some(_),
            ..
        }]
    ));
    let quality = RawWlan {
        quality: Some(140),
        ..raw(SOURCE_MSM, msm::SIGNAL_QUALITY_CHANGE)
    };
    assert!(matches!(
        mapper.map(&quality)[..],
        [Event::Signal { quality: 100, .. }]
    ));
    let radio = RawWlan {
        radio_on: Some(false),
        ..raw(SOURCE_MSM, msm::RADIO_STATE_CHANGE)
    };
    assert!(matches!(
        mapper.map(&radio)[..],
        [Event::Radio { on: false, .. }]
    ));
    assert!(
        mapper.map(&raw(SOURCE_ACM, 7)).is_empty(),
        "a scan is nothing"
    );
}

#[test]
fn a_failed_attempt_after_a_drop_is_no_new_drop_and_an_msm_reconnect_rearms() {
    let mut mapper = Mapper::default();
    connect(&mut mapper);
    assert_eq!(mapper.map(&raw(SOURCE_MSM, msm::DISCONNECTED)).len(), 1);
    assert!(mapper.map(&raw(SOURCE_ACM, acm::DISCONNECTED)).is_empty());
    assert!(
        mapper.map(&raw(SOURCE_MSM, msm::DISASSOCIATING)).is_empty(),
        "the teardown of a failed attempt"
    );
    mapper.map(&raw(SOURCE_MSM, msm::CONNECTED));
    assert_eq!(mapper.map(&raw(SOURCE_MSM, msm::DISCONNECTED)).len(), 1);
}
#[cfg(windows)]
#[test]
fn the_numbers_are_those_of_windows_sys() {
    use windows_sys::Win32::NetworkManagement::WiFi as w;
    assert_eq!(SOURCE_ACM, w::WLAN_NOTIFICATION_SOURCE_ACM);
    assert_eq!(SOURCE_MSM, w::WLAN_NOTIFICATION_SOURCE_MSM);
    assert_eq!(
        acm::CONNECTION_COMPLETE,
        w::wlan_notification_acm_connection_complete as u32
    );
    assert_eq!(
        acm::DISCONNECTING,
        w::wlan_notification_acm_disconnecting as u32
    );
    assert_eq!(
        acm::DISCONNECTED,
        w::wlan_notification_acm_disconnected as u32
    );
    assert_eq!(msm::CONNECTED, w::wlan_notification_msm_connected as u32);
    assert_eq!(
        msm::ROAMING_START,
        w::wlan_notification_msm_roaming_start as u32
    );
    assert_eq!(
        msm::SIGNAL_QUALITY_CHANGE,
        w::wlan_notification_msm_signal_quality_change as u32
    );
    assert_eq!(
        msm::RADIO_STATE_CHANGE,
        w::wlan_notification_msm_radio_state_change as u32
    );
    assert_eq!(
        msm::DISASSOCIATING,
        w::wlan_notification_msm_disassociating as u32
    );
    assert_eq!(
        msm::DISCONNECTED,
        w::wlan_notification_msm_disconnected as u32
    );
    assert_eq!(
        reason::DRIVER_DISCONNECTED,
        w::WLAN_REASON_CODE_DRIVER_DISCONNECTED
    );
    assert_eq!(reason::USER_DENIED, w::WLAN_REASON_CODE_USER_DENIED);
    assert_eq!(
        reason::PROFILE_CHANGED_OR_DELETED,
        w::WLAN_REASON_CODE_PROFILE_CHANGED_OR_DELETED
    );
    assert_eq!(
        reason::AUTO_CONNECTION_NOT_ALLOWED,
        w::WLAN_REASON_CODE_AUTO_CONNECTION_NOT_ALLOWED
    );
    assert_eq!(reason::USER_CANCELLED, w::WLAN_REASON_CODE_USER_CANCELLED);
    assert_eq!(reason::ROAMING_FAILURE, w::WLAN_REASON_CODE_ROAMING_FAILURE);
}
