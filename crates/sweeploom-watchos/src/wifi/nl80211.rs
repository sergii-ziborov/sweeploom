//! The nl80211 numbers SweepLoom reads, one table (R5 of the spec: values copied from
//! `include/uapi/linux/nl80211.h` and `genetlink.h`; `tests_nl.rs` asserts them), the four
//! read-only requests, and the decoders of events and dump replies. Pure and cfg-free.

use super::nl::{self, Builder, Genl, NLM_F_ACK, NLM_F_DUMP, NLM_F_REQUEST};
use super::{Event, Mac, Pmf, Security, Ssid, ieee};

/// The generic netlink controller (`genetlink.h`).
pub(crate) mod ctrl {
    /// `GENL_ID_CTRL`.
    pub(crate) const ID: u16 = 0x10;
    /// `CTRL_CMD_GETFAMILY`.
    pub(crate) const CMD_GETFAMILY: u8 = 3;
    /// `CTRL_ATTR_FAMILY_ID`.
    pub(crate) const FAMILY_ID: u16 = 1;
    /// `CTRL_ATTR_FAMILY_NAME`.
    pub(crate) const FAMILY_NAME: u16 = 2;
    /// `CTRL_ATTR_MCAST_GROUPS`.
    pub(crate) const MCAST_GROUPS: u16 = 7;
    /// `CTRL_ATTR_MCAST_GRP_NAME`.
    pub(crate) const GRP_NAME: u16 = 1;
    /// `CTRL_ATTR_MCAST_GRP_ID`.
    pub(crate) const GRP_ID: u16 = 2;
}

/// `enum nl80211_commands`.
pub(crate) mod cmd {
    /// `NL80211_CMD_GET_INTERFACE` (a request).
    pub(crate) const GET_INTERFACE: u8 = 5;
    /// `NL80211_CMD_NEW_INTERFACE` (its replies).
    pub(crate) const NEW_INTERFACE: u8 = 7;
    /// `NL80211_CMD_GET_STATION`.
    pub(crate) const GET_STATION: u8 = 17;
    /// `NL80211_CMD_NEW_STATION`.
    pub(crate) const NEW_STATION: u8 = 19;
    /// `NL80211_CMD_GET_SCAN`.
    pub(crate) const GET_SCAN: u8 = 32;
    /// `NL80211_CMD_NEW_SCAN_RESULTS`.
    pub(crate) const NEW_SCAN_RESULTS: u8 = 34;
    /// `NL80211_CMD_DEAUTHENTICATE`.
    pub(crate) const DEAUTHENTICATE: u8 = 39;
    /// `NL80211_CMD_DISASSOCIATE`.
    pub(crate) const DISASSOCIATE: u8 = 40;
    /// `NL80211_CMD_CONNECT`.
    pub(crate) const CONNECT: u8 = 46;
    /// `NL80211_CMD_ROAM`.
    pub(crate) const ROAM: u8 = 47;
    /// `NL80211_CMD_DISCONNECT`.
    pub(crate) const DISCONNECT: u8 = 48;
    /// `NL80211_CMD_UNPROT_DEAUTHENTICATE`.
    pub(crate) const UNPROT_DEAUTHENTICATE: u8 = 70;
    /// `NL80211_CMD_UNPROT_DISASSOCIATE`.
    pub(crate) const UNPROT_DISASSOCIATE: u8 = 71;
}

/// `enum nl80211_attrs`.
pub(crate) mod attr {
    /// `NL80211_ATTR_WIPHY`.
    #[cfg_attr(not(test), allow(dead_code))]
    pub(crate) const WIPHY: u16 = 1;
    /// `NL80211_ATTR_IFINDEX`.
    pub(crate) const IFINDEX: u16 = 3;
    /// `NL80211_ATTR_IFNAME`.
    pub(crate) const IFNAME: u16 = 4;
    /// `NL80211_ATTR_IFTYPE`.
    pub(crate) const IFTYPE: u16 = 5;
    /// `NL80211_ATTR_MAC`.
    pub(crate) const MAC: u16 = 6;
    /// `NL80211_ATTR_STA_INFO`.
    pub(crate) const STA_INFO: u16 = 21;
    /// `NL80211_ATTR_BSS`.
    pub(crate) const BSS: u16 = 47;
    /// `NL80211_ATTR_FRAME`.
    pub(crate) const FRAME: u16 = 51;
    /// `NL80211_ATTR_SSID`.
    pub(crate) const SSID: u16 = 52;
    /// `NL80211_ATTR_REASON_CODE`.
    pub(crate) const REASON_CODE: u16 = 54;
    /// `NL80211_ATTR_DISCONNECTED_BY_AP`.
    pub(crate) const DISCONNECTED_BY_AP: u16 = 71;
    /// `NL80211_ATTR_STATUS_CODE`.
    pub(crate) const STATUS_CODE: u16 = 72;
    /// `NL80211_ATTR_REQ_IE`.
    pub(crate) const REQ_IE: u16 = 77;
}

/// `enum nl80211_bss`.
pub(crate) mod bss {
    /// `NL80211_BSS_BSSID`.
    pub(crate) const BSSID: u16 = 1;
    /// `NL80211_BSS_INFORMATION_ELEMENTS`.
    pub(crate) const INFORMATION_ELEMENTS: u16 = 6;
    /// `NL80211_BSS_STATUS`.
    pub(crate) const STATUS: u16 = 9;
    /// `NL80211_BSS_STATUS_ASSOCIATED`.
    pub(crate) const ASSOCIATED: u32 = 1;
}

/// `enum nl80211_sta_info` and `enum nl80211_sta_flags`.
pub(crate) mod sta {
    /// `NL80211_STA_INFO_SIGNAL` (s8, dBm).
    pub(crate) const SIGNAL: u16 = 7;
    /// `NL80211_STA_INFO_STA_FLAGS` (`struct nl80211_sta_flag_update`).
    pub(crate) const STA_FLAGS: u16 = 17;
    /// `NL80211_STA_FLAG_MFP`.
    pub(crate) const FLAG_MFP: u32 = 4;
}

/// `NL80211_IFTYPE_MONITOR`.
pub(crate) const IFTYPE_MONITOR: u32 = 6;

/// The only requests SweepLoom sends: the family lookup and three read-only dumps.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(crate) enum Request {
    /// Ask the controller for the nl80211 family and its groups.
    Family,
    /// Dump the interfaces.
    Interfaces,
    /// Dump the stations (the access point) of an interface.
    Station(u32),
    /// Dump the scan results of an interface.
    Scan(u32),
}

impl Request {
    /// The message bytes.
    pub(crate) fn encode(self, family: u16, seq: u32) -> Vec<u8> {
        let dump = NLM_F_REQUEST | NLM_F_DUMP;
        match self {
            Self::Family => Builder::new(
                ctrl::ID,
                NLM_F_REQUEST | NLM_F_ACK,
                seq,
                ctrl::CMD_GETFAMILY,
                1,
            )
            .str(ctrl::FAMILY_NAME, "nl80211")
            .finish(),
            Self::Interfaces => Builder::new(family, dump, seq, cmd::GET_INTERFACE, 1).finish(),
            Self::Station(ifindex) => Builder::new(family, dump, seq, cmd::GET_STATION, 1)
                .u32(attr::IFINDEX, ifindex)
                .finish(),
            Self::Scan(ifindex) => Builder::new(family, dump, seq, cmd::GET_SCAN, 1)
                .u32(attr::IFINDEX, ifindex)
                .finish(),
        }
    }
}

/// The family id and the `mlme` group id from a `GETFAMILY` reply.
pub(crate) fn family(reply: &Genl<'_>) -> Option<(u16, Option<u32>)> {
    let id = nl::attr(reply.attrs, ctrl::FAMILY_ID).and_then(nl::as_u16)?;
    let mlme = nl::attr(reply.attrs, ctrl::MCAST_GROUPS).and_then(|groups| {
        nl::attrs(groups).into_iter().find_map(|(_, group)| {
            let name = nl::attr(group, ctrl::GRP_NAME).map(nl::as_str)?;
            (name == "mlme").then(|| nl::attr(group, ctrl::GRP_ID).and_then(nl::as_u32))?
        })
    });
    Some((id, mlme))
}

/// One interface from the `GET_INTERFACE` dump.
#[derive(Clone, Debug, PartialEq, Eq)]
pub(crate) struct Iface {
    /// Index.
    pub index: u32,
    /// Name.
    pub name: String,
    /// Our address on it.
    pub mac: Option<Mac>,
    /// Already in monitor mode.
    pub monitor: bool,
    /// The network it is on.
    pub ssid: Option<Ssid>,
}

fn mac_of(body: &[u8]) -> Option<Mac> {
    Some(Mac(body.get(..6)?.try_into().ok()?))
}

/// Decode a `NEW_INTERFACE` dump reply.
pub(crate) fn iface(msg: &Genl<'_>) -> Option<Iface> {
    (msg.cmd == cmd::NEW_INTERFACE).then_some(())?;
    Some(Iface {
        index: nl::attr(msg.attrs, attr::IFINDEX).and_then(nl::as_u32)?,
        name: nl::attr(msg.attrs, attr::IFNAME)
            .map(nl::as_str)
            .unwrap_or_default(),
        mac: nl::attr(msg.attrs, attr::MAC).and_then(mac_of),
        monitor: nl::attr(msg.attrs, attr::IFTYPE).and_then(nl::as_u32) == Some(IFTYPE_MONITOR),
        ssid: nl::attr(msg.attrs, attr::SSID).map(|s| Ssid(s.to_vec())),
    })
}

/// The access point's address, whether frame protection is on, and the signal in dBm, from a
/// `NEW_STATION` dump reply.
pub(crate) fn station(msg: &Genl<'_>) -> Option<(Mac, bool, Option<i8>)> {
    (msg.cmd == cmd::NEW_STATION).then_some(())?;
    let mac = nl::attr(msg.attrs, attr::MAC).and_then(mac_of)?;
    let info = nl::attr(msg.attrs, attr::STA_INFO).unwrap_or(&[]);
    let flags = nl::attr(info, sta::STA_FLAGS).unwrap_or(&[]);
    let set = flags.get(4..8).and_then(nl::as_u32).unwrap_or(0);
    let signal = nl::attr(info, sta::SIGNAL)
        .and_then(|b| b.first())
        .map(|b| i8::from_ne_bytes([*b]));
    Some((mac, set & (1 << sta::FLAG_MFP) != 0, signal))
}

/// The associated access point and its elements from a `NEW_SCAN_RESULTS` dump reply.
pub(crate) fn scan_bss(msg: &Genl<'_>) -> Option<(Mac, Vec<u8>)> {
    (msg.cmd == cmd::NEW_SCAN_RESULTS).then_some(())?;
    let bss = nl::attr(msg.attrs, attr::BSS)?;
    let status = nl::attr(bss, bss::STATUS).and_then(nl::as_u32);
    (status == Some(bss::ASSOCIATED)).then_some(())?;
    let mac = nl::attr(bss, bss::BSSID).and_then(mac_of)?;
    Some((
        mac,
        nl::attr(bss, bss::INFORMATION_ELEMENTS)
            .unwrap_or(&[])
            .to_vec(),
    ))
}

/// The interface index of an event.
pub(crate) fn ifindex(msg: &Genl<'_>) -> Option<u32> {
    nl::attr(msg.attrs, attr::IFINDEX).and_then(nl::as_u32)
}

fn connected(msg: &Genl<'_>, iface: &str) -> Event {
    let req = nl::attr(msg.attrs, attr::REQ_IE).unwrap_or(&[]);
    let (security, pmf) = if req.is_empty() {
        (Security::Unknown, Pmf::Unknown)
    } else {
        ieee::rsn(req)
    };
    Event::Connected {
        iface: iface.to_owned(),
        ssid: ieee::ssid(req),
        bssid: nl::attr(msg.attrs, attr::MAC).and_then(mac_of),
        security,
        pmf,
    }
}

/// Decode an `mlme` event for interface `iface`. Unknown commands give nothing.
pub(crate) fn decode(msg: &Genl<'_>, iface: &str) -> Vec<Event> {
    let frame = |dropped: bool| {
        let frame = ieee::mgmt(nl::attr(msg.attrs, attr::FRAME)?)?;
        Some(Event::Mgmt {
            iface: iface.to_owned(),
            frame: frame.frame,
            sa: frame.sa,
            da: frame.da,
            bssid: frame.bssid,
            reason: frame.reason,
            protected: frame.protected,
            unprotected_dropped: dropped,
            monitor: false,
        })
    };
    let one = |event: Option<Event>| event.into_iter().collect();
    match msg.cmd {
        cmd::DEAUTHENTICATE | cmd::DISASSOCIATE => one(frame(false)),
        cmd::UNPROT_DEAUTHENTICATE | cmd::UNPROT_DISASSOCIATE => one(frame(true)),
        cmd::DISCONNECT => vec![Event::Disconnected {
            iface: iface.to_owned(),
            bssid: None,
            by_ap: Some(nl::attr(msg.attrs, attr::DISCONNECTED_BY_AP).is_some()),
            reason: nl::attr(msg.attrs, attr::REASON_CODE).and_then(nl::as_u16),
            os_code: None,
            os_text: None,
        }],
        cmd::CONNECT => {
            let status = nl::attr(msg.attrs, attr::STATUS_CODE).and_then(nl::as_u16);
            if status.is_some_and(|s| s != 0) {
                return Vec::new();
            }
            vec![connected(msg, iface)]
        }
        cmd::ROAM => {
            let bssid = nl::attr(msg.attrs, attr::MAC).and_then(mac_of);
            vec![
                Event::Roam {
                    iface: iface.to_owned(),
                    start: false,
                    bssid,
                },
                connected(msg, iface),
            ]
        }
        _ => Vec::new(),
    }
}
