//! WLAN notifications (ACM and MSM) to events. Pure and cfg-free: the callback in `win.rs` copies
//! each notification into a [`RawWlan`] and calls [`Mapper::map`]; nothing here calls wlanapi.
//!
//! The order heuristic (B.3 of the spec, marked unverified, Q4): when MSM `disassociating` or
//! `disconnected` comes before ACM `disconnecting`, the link went away under Windows (access
//! point, driver or radio). When ACM `disconnecting` comes first, Windows started it, and the
//! `Disconnecting` event it gives lets the judge mark the drop as local.

use std::collections::HashMap;

use super::{Event, Mac, Pmf, Security, Ssid};

/// `WLAN_NOTIFICATION_SOURCE_ACM`.
pub(crate) const SOURCE_ACM: u32 = 0x08;
/// `WLAN_NOTIFICATION_SOURCE_MSM`.
pub(crate) const SOURCE_MSM: u32 = 0x10;

/// ACM notification codes (`WLAN_NOTIFICATION_ACM`).
pub(crate) mod acm {
    /// `wlan_notification_acm_connection_complete`.
    pub(crate) const CONNECTION_COMPLETE: u32 = 10;
    /// `wlan_notification_acm_disconnecting`.
    pub(crate) const DISCONNECTING: u32 = 20;
    /// `wlan_notification_acm_disconnected`.
    pub(crate) const DISCONNECTED: u32 = 21;
}

/// MSM notification codes (`WLAN_NOTIFICATION_MSM`).
pub(crate) mod msm {
    /// `wlan_notification_msm_associated`.
    pub(crate) const ASSOCIATED: u32 = 2;
    /// `wlan_notification_msm_connected`.
    pub(crate) const CONNECTED: u32 = 4;
    /// `wlan_notification_msm_roaming_start`.
    pub(crate) const ROAMING_START: u32 = 5;
    /// `wlan_notification_msm_roaming_end`.
    pub(crate) const ROAMING_END: u32 = 6;
    /// `wlan_notification_msm_radio_state_change`.
    pub(crate) const RADIO_STATE_CHANGE: u32 = 7;
    /// `wlan_notification_msm_signal_quality_change`.
    pub(crate) const SIGNAL_QUALITY_CHANGE: u32 = 8;
    /// `wlan_notification_msm_disassociating`.
    pub(crate) const DISASSOCIATING: u32 = 9;
    /// `wlan_notification_msm_disconnected`.
    pub(crate) const DISCONNECTED: u32 = 10;
}

/// WLAN reason codes SweepLoom names (the fixtures use all of them; the judge in the GUI keeps its
/// own copy of the local ones).
#[cfg_attr(not(test), allow(dead_code))]
pub(crate) mod reason {
    /// `WLAN_REASON_CODE_SUCCESS`.
    pub(crate) const SUCCESS: u32 = 0;
    /// `WLAN_REASON_CODE_USER_CANCELLED`.
    pub(crate) const USER_CANCELLED: u32 = 229_377;
    /// `WLAN_REASON_CODE_ROAMING_FAILURE`.
    pub(crate) const ROAMING_FAILURE: u32 = 229_384;
    /// `WLAN_REASON_CODE_DRIVER_DISCONNECTED`.
    pub(crate) const DRIVER_DISCONNECTED: u32 = 229_387;
    /// `WLAN_REASON_CODE_USER_DENIED`.
    pub(crate) const USER_DENIED: u32 = 163_844;
    /// `WLAN_REASON_CODE_PROFILE_CHANGED_OR_DELETED`.
    pub(crate) const PROFILE_CHANGED_OR_DELETED: u32 = 163_852;
    /// `WLAN_REASON_CODE_AUTO_CONNECTION_NOT_ALLOWED`.
    pub(crate) const AUTO_CONNECTION_NOT_ALLOWED: u32 = 524_314;
}

/// One notification, copied out of the callback.
#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub(crate) struct RawWlan {
    /// `NotificationSource`.
    pub source: u32,
    /// `NotificationCode`.
    pub code: u32,
    /// Interface name (its description).
    pub iface: String,
    /// `dot11Ssid` (ACM and MSM data).
    pub ssid: Option<Vec<u8>>,
    /// `dot11MacAddr` (MSM data): the access point.
    pub bssid: Option<[u8; 6]>,
    /// `wlanReasonCode`.
    pub reason: u32,
    /// The `u32` payload of `signal_quality_change` (0 to 100).
    pub quality: Option<u32>,
    /// `radio_state_change`: software and hardware radio on.
    pub radio_on: Option<bool>,
}

/// Per-interface state of the link, for the order heuristic.
#[derive(Clone, Debug, Default)]
struct Link {
    told: bool,
    bssid: Option<Mac>,
    /// Known to be down: a drop was told, and no `connected` came since. A teardown of a
    /// failed attempt then is no new drop. Unknown at start counts as up.
    down: bool,
}

/// Maps notifications to events, one link state per interface.
#[derive(Debug, Default)]
pub(crate) struct Mapper {
    links: HashMap<String, Link>,
}

impl Mapper {
    /// The events one notification gives.
    pub(crate) fn map(&mut self, raw: &RawWlan) -> Vec<Event> {
        let iface = raw.iface.clone();
        let link = self.links.entry(iface.clone()).or_default();
        let bssid = raw.bssid.map(Mac).filter(|m| m.0 != [0; 6]);
        match (raw.source, raw.code) {
            (SOURCE_MSM, msm::ASSOCIATED) => {
                link.bssid = bssid.or(link.bssid);
                Vec::new()
            }
            (SOURCE_MSM, msm::CONNECTED) => {
                // Up again, also after an MSM-only reconnect that ACM never reported.
                link.bssid = bssid.or(link.bssid);
                (link.told, link.down) = (false, false);
                Vec::new()
            }
            (SOURCE_ACM, acm::CONNECTION_COMPLETE) if raw.reason == reason::SUCCESS => {
                *link = Link {
                    told: false,
                    bssid: link.bssid,
                    down: false,
                };
                vec![Event::Connected {
                    iface,
                    ssid: raw.ssid.clone().map(Ssid),
                    bssid: link.bssid,
                    security: Security::Unknown,
                    pmf: Pmf::Unknown,
                }]
            }
            (SOURCE_ACM, acm::DISCONNECTING) => vec![Event::Disconnecting { iface }],
            (SOURCE_MSM, msm::DISASSOCIATING | msm::DISCONNECTED) => {
                if link.told || link.down {
                    return Vec::new();
                }
                (link.told, link.down) = (true, true);
                let gone = Event::Disconnected {
                    iface,
                    bssid: bssid.or(link.bssid),
                    by_ap: None,
                    reason: None,
                    os_code: Some(raw.reason),
                    os_text: None,
                };
                vec![gone]
            }
            (SOURCE_ACM, acm::DISCONNECTED) => {
                let was = std::mem::take(link);
                link.down = true;
                if was.told || was.down {
                    return Vec::new();
                }
                vec![Event::Disconnected {
                    iface,
                    bssid: was.bssid,
                    by_ap: None,
                    reason: None,
                    os_code: Some(raw.reason),
                    os_text: None,
                }]
            }
            (SOURCE_MSM, msm::ROAMING_START | msm::ROAMING_END) => {
                let start = raw.code == msm::ROAMING_START;
                if !start {
                    link.bssid = bssid.or(link.bssid);
                }
                vec![Event::Roam {
                    iface,
                    start,
                    bssid,
                }]
            }
            (SOURCE_MSM, msm::SIGNAL_QUALITY_CHANGE) => raw.quality.map_or_else(Vec::new, |q| {
                vec![Event::Signal {
                    iface,
                    quality: u8::try_from(q.min(100)).unwrap_or(100),
                }]
            }),
            (SOURCE_MSM, msm::RADIO_STATE_CHANGE) => raw
                .radio_on
                .map_or_else(Vec::new, |on| vec![Event::Radio { iface, on }]),
            _ => Vec::new(),
        }
    }
}

#[cfg(test)]
#[path = "../tests_win_map.rs"]
mod tests;
