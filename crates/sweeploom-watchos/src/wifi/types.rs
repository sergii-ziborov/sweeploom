//! The event model of the Wi-Fi listener (frozen, W2-0).

use std::time::SystemTime;

use super::{Mac, Ssid};

/// Security of a network, weakest first.
#[derive(Clone, Copy, Debug, PartialEq, Eq, PartialOrd, Ord, Hash)]
pub enum Security {
    /// No encryption.
    Open,
    /// WEP.
    Wep,
    /// WPA with TKIP.
    WpaTkip,
    /// WPA2 with a password.
    Wpa2Personal,
    /// WPA2 with 802.1X.
    Wpa2Enterprise,
    /// Opportunistic wireless encryption.
    Owe,
    /// WPA3 with WPA2 fallback.
    Wpa3Transition,
    /// WPA3 with a password (SAE).
    Wpa3Personal,
    /// WPA3 with 802.1X.
    Wpa3Enterprise,
    /// Not reported.
    Unknown,
}

/// Protected management frames (802.11w).
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash)]
pub enum Pmf {
    /// Required: forged disconnect frames are rejected.
    Required,
    /// Capable: used when both sides agree.
    Capable,
    /// Off.
    Off,
    /// Not reported.
    Unknown,
}

/// A management frame that ends a link.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Frame {
    /// Deauthentication.
    Deauth,
    /// Disassociation.
    Disassoc,
}

/// One thing the listener saw.
#[derive(Clone, Debug, PartialEq)]
pub enum Event {
    /// Joined a network, or learned more about the current one.
    Connected {
        /// Interface name or GUID.
        iface: String,
        /// Network name, when the OS shows it.
        ssid: Option<Ssid>,
        /// Access point address, when the OS shows it.
        bssid: Option<Mac>,
        /// Security.
        security: Security,
        /// Frame protection.
        pmf: Pmf,
    },
    /// Windows started to disconnect (it comes first when Windows itself starts it).
    Disconnecting {
        /// Interface.
        iface: String,
    },
    /// The link went away.
    Disconnected {
        /// Interface.
        iface: String,
        /// Access point it was on.
        bssid: Option<Mac>,
        /// Linux: the access point ended it. `None` when the OS does not say.
        by_ap: Option<bool>,
        /// 802.11 reason code.
        reason: Option<u16>,
        /// The OS's own code (Windows).
        os_code: Option<u32>,
        /// The OS's own text.
        os_text: Option<String>,
    },
    /// Moving between access points.
    Roam {
        /// Interface.
        iface: String,
        /// Roaming started (false: ended).
        start: bool,
        /// Access point.
        bssid: Option<Mac>,
    },
    /// A deauthentication or disassociation frame.
    Mgmt {
        /// Interface.
        iface: String,
        /// Which frame.
        frame: Frame,
        /// Sender address.
        sa: Mac,
        /// Destination address.
        da: Mac,
        /// Access point address.
        bssid: Mac,
        /// 802.11 reason code, when the frame was long enough.
        reason: Option<u16>,
        /// The frame was protected.
        protected: bool,
        /// The OS dropped it because it was not protected while protection was on.
        unprotected_dropped: bool,
        /// Read from a monitor interface.
        monitor: bool,
    },
    /// Signal quality, 0 to 100.
    Signal {
        /// Interface.
        iface: String,
        /// Quality.
        quality: u8,
    },
    /// The radio was switched.
    Radio {
        /// Interface.
        iface: String,
        /// On.
        on: bool,
    },
    /// The computer is going to sleep or waking.
    Power {
        /// Sleeping.
        sleeping: bool,
    },
    /// Our own address, to tell "sent by us" from "sent by the access point".
    Own {
        /// Interface.
        iface: String,
        /// Address.
        mac: Mac,
    },
    /// The listener itself.
    Status(Status),
}

/// An event and when it arrived.
#[derive(Clone, Debug, PartialEq)]
pub struct Stamped {
    /// When.
    pub at: SystemTime,
    /// What.
    pub event: Event,
}

/// How the listener is doing.
#[derive(Clone, Debug, PartialEq)]
pub enum Status {
    /// Listening through this backend.
    Listening(Backend),
    /// No Wi-Fi adapter.
    NoAdapter,
    /// Network names are hidden, and why.
    NamesHidden(&'static str),
    /// The OS does not give reasons, and why.
    ReasonsUnavailable(&'static str),
    /// The monitor path needs `CAP_NET_RAW`.
    MonitorNeedsCapNetRaw,
    /// This many events were lost.
    Dropped(u32),
    /// The listener failed.
    Failed(String),
    /// This OS or edition has no listener.
    Unsupported,
}

/// Which listener runs.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Backend {
    /// Windows WLAN notifications and the WLAN-AutoConfig event log.
    WindowsWlan,
    /// Linux nl80211 `mlme` multicast.
    LinuxNl80211,
    /// Linux nl80211 plus an existing monitor interface.
    LinuxNl80211Monitor,
    /// macOS CoreWLAN events.
    MacCoreWlan,
    /// macOS CoreWLAN plus the unified log.
    MacCoreWlanLog,
}

/// What the listener may read.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub struct Options {
    /// Linux: read frames from an interface that is already in monitor mode.
    pub monitor: bool,
    /// macOS: read reasons from the unified log.
    pub mac_log: bool,
}
