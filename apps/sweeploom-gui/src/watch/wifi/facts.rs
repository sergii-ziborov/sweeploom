//! `WifiFacts` on disk: the "Network at the time" card survives a restart. Access point addresses
//! keep only their manufacturer part, so the file holds no full hardware address.

use serde::{Deserialize, Serialize};
use sweeploom_watchos::wifi::{Backend, Pmf, Security};

use super::{Cause, DisconnectFact, WifiFacts};
use crate::watch::finding::BLIND;
use crate::watch::memory::{from_ms, ms};

/// Where the PMF state came from, in words (B.5 of the spec).
pub(crate) const PMF_FROM: &[&str] = &[
    "the access point's RSN element",
    "our association request",
    "WPA3 implies it",
    "not reported",
];

/// One disconnect on disk.
#[derive(Clone, Debug, Default, PartialEq, Serialize, Deserialize)]
pub(crate) struct DropFile {
    at_ms: u64,
    cause: String,
    reason: Option<u16>,
    signal: Option<u8>,
    frames: u32,
}

/// The card on disk.
#[derive(Clone, Debug, Default, PartialEq, Serialize, Deserialize)]
#[serde(default)]
pub(crate) struct FactsFile {
    /// Last disconnect, unix ms (the cap drops the oldest).
    pub at_ms: u64,
    ssid: Option<String>,
    iface: String,
    backend: Option<String>,
    before: Option<String>,
    before_local: bool,
    after: Option<String>,
    sec_before: Option<String>,
    sec_after: Option<String>,
    pmf: String,
    pmf_from: String,
    drops: Vec<DropFile>,
    hidden: Vec<String>,
}

/// `02:00:00:…`: the manufacturer part of an address.
pub(crate) fn oui(mac: &str) -> String {
    let head: Vec<&str> = mac.split(':').take(3).collect();
    if head.len() == 3 && !mac.ends_with('…') {
        format!("{}:…", head.join(":"))
    } else {
        mac.to_owned()
    }
}

/// Words for a security type.
pub(crate) const fn security_word(security: Security) -> &'static str {
    match security {
        Security::Open => "open",
        Security::Wep => "wep",
        Security::WpaTkip => "wpa",
        Security::Wpa2Personal => "wpa2",
        Security::Wpa2Enterprise => "wpa2-enterprise",
        Security::Owe => "owe",
        Security::Wpa3Transition => "wpa3-transition",
        Security::Wpa3Personal => "wpa3",
        Security::Wpa3Enterprise => "wpa3-enterprise",
        Security::Unknown => "unknown",
    }
}

const SECURITIES: [Security; 10] = [
    Security::Open,
    Security::Wep,
    Security::WpaTkip,
    Security::Wpa2Personal,
    Security::Wpa2Enterprise,
    Security::Owe,
    Security::Wpa3Transition,
    Security::Wpa3Personal,
    Security::Wpa3Enterprise,
    Security::Unknown,
];

/// Back from [`security_word`].
pub(crate) fn security_of(word: &str) -> Security {
    SECURITIES
        .into_iter()
        .find(|s| security_word(*s) == word)
        .unwrap_or(Security::Unknown)
}

/// Words for PMF.
pub(crate) const fn pmf_word(pmf: Pmf) -> &'static str {
    match pmf {
        Pmf::Required => "required",
        Pmf::Capable => "capable",
        Pmf::Off => "off",
        Pmf::Unknown => "unknown",
    }
}

/// Back from [`pmf_word`].
pub(crate) fn pmf_of(word: &str) -> Pmf {
    [Pmf::Required, Pmf::Capable, Pmf::Off]
        .into_iter()
        .find(|p| pmf_word(*p) == word)
        .unwrap_or(Pmf::Unknown)
}

/// Words for a backend.
pub(crate) const fn backend_word(backend: Backend) -> &'static str {
    match backend {
        Backend::WindowsWlan => "Windows WLAN",
        Backend::LinuxNl80211 => "Linux nl80211",
        Backend::LinuxNl80211Monitor => "Linux nl80211 + monitor",
        Backend::MacCoreWlan => "macOS CoreWLAN",
        Backend::MacCoreWlanLog => "macOS CoreWLAN + log",
    }
}

const BACKENDS: [Backend; 5] = [
    Backend::WindowsWlan,
    Backend::LinuxNl80211,
    Backend::LinuxNl80211Monitor,
    Backend::MacCoreWlan,
    Backend::MacCoreWlanLog,
];

/// Words for a cause.
pub(crate) const fn cause_word(cause: Cause) -> &'static str {
    match cause {
        Cause::Local => "ended by this computer",
        Cause::Roam => "roamed",
        Cause::WeakSignal => "weak signal",
        Cause::ApFrames => "access point sent a disconnect frame",
        Cause::Unexplained => "unexplained (good signal)",
    }
}

const CAUSES: [Cause; 5] = [
    Cause::Local,
    Cause::Roam,
    Cause::WeakSignal,
    Cause::ApFrames,
    Cause::Unexplained,
];

impl FactsFile {
    /// On disk.
    pub(crate) fn from_facts(facts: &WifiFacts) -> Self {
        Self {
            at_ms: facts.disconnects.last().map_or(0, |d| ms(d.at)),
            ssid: facts.ssid.clone(),
            iface: facts.iface.clone(),
            backend: facts.backend.map(|b| backend_word(b).to_owned()),
            before: facts.bssid_before.as_deref().map(oui),
            before_local: facts.before_local,
            after: facts.bssid_after.as_deref().map(oui),
            sec_before: facts.security_before.map(|s| security_word(s).to_owned()),
            sec_after: facts.security_after.map(|s| security_word(s).to_owned()),
            pmf: pmf_word(facts.pmf).to_owned(),
            pmf_from: facts.pmf_from.to_owned(),
            drops: (facts.disconnects.iter())
                .map(|d| DropFile {
                    at_ms: ms(d.at),
                    cause: cause_word(d.cause).to_owned(),
                    reason: d.reason,
                    signal: d.signal,
                    frames: d.frames,
                })
                .collect(),
            hidden: facts.hidden.iter().map(|h| (*h).to_owned()).collect(),
        }
    }

    /// Back in memory.
    pub(crate) fn to_facts(&self) -> WifiFacts {
        let find = |list: &[&'static str], text: &str| list.iter().copied().find(|t| *t == text);
        WifiFacts {
            ssid: self.ssid.clone(),
            iface: self.iface.clone(),
            backend: (self.backend.as_deref())
                .and_then(|w| BACKENDS.into_iter().find(|b| backend_word(*b) == w)),
            bssid_before: self.before.clone(),
            before_local: self.before_local,
            bssid_after: self.after.clone(),
            security_before: self.sec_before.as_deref().map(security_of),
            security_after: self.sec_after.as_deref().map(security_of),
            pmf: pmf_of(&self.pmf),
            pmf_from: find(PMF_FROM, &self.pmf_from).unwrap_or("not reported"),
            disconnects: (self.drops.iter())
                .map(|d| DisconnectFact {
                    at: from_ms(d.at_ms),
                    cause: (CAUSES.into_iter())
                        .find(|c| cause_word(*c) == d.cause)
                        .unwrap_or(Cause::Unexplained),
                    reason: d.reason,
                    signal: d.signal,
                    frames: d.frames,
                })
                .collect(),
            hidden: self.hidden.iter().filter_map(|h| find(BLIND, h)).collect(),
        }
    }
}
