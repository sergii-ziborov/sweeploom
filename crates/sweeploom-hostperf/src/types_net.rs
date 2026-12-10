//! Network readings: interface counters, adapter details and Wi-Fi. Frozen (M0).

/// What kind of link an interface is.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum IfKind {
    /// Wired.
    Ethernet,
    /// Wireless LAN.
    Wifi,
    /// Mobile broadband.
    Cellular,
    /// A tunnel (VPN, `utun`).
    Vpn,
    /// Anything else.
    Other,
}

impl IfKind {
    /// Short word for lists.
    #[must_use]
    pub const fn label(self) -> &'static str {
        match self {
            Self::Ethernet => "Ethernet",
            Self::Wifi => "Wi-Fi",
            Self::Cellular => "Cellular",
            Self::Vpn => "VPN",
            Self::Other => "Other",
        }
    }
}

/// Cumulative bytes of one hardware interface. Never rates.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct IfTotals {
    /// Stable id (the adapter GUID, or the interface name).
    pub id: String,
    /// Name shown to the user, such as "Wi-Fi".
    pub name: String,
    /// Link kind.
    pub kind: IfKind,
    /// Receive link speed in bits per second.
    pub speed_bps: Option<u64>,
    /// Bytes received since boot.
    pub rx: u64,
    /// Bytes sent since boot.
    pub tx: u64,
}

/// Radio band.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum WifiBand {
    /// 2.4 GHz.
    Ghz2_4,
    /// 5 GHz.
    Ghz5,
    /// 6 GHz.
    Ghz6,
}

impl WifiBand {
    /// Band of a centre frequency in MHz.
    #[must_use]
    pub const fn from_mhz(mhz: u32) -> Option<Self> {
        match mhz {
            2400..=2500 => Some(Self::Ghz2_4),
            4900..=5895 => Some(Self::Ghz5),
            5925..=7125 => Some(Self::Ghz6),
            _ => None,
        }
    }

    /// "2.4 GHz", "5 GHz" or "6 GHz".
    #[must_use]
    pub const fn label(self) -> &'static str {
        match self {
            Self::Ghz2_4 => "2.4 GHz",
            Self::Ghz5 => "5 GHz",
            Self::Ghz6 => "6 GHz",
        }
    }
}

/// Channel number of a centre frequency in MHz (2.4, 5 and 6 GHz plans).
#[must_use]
pub const fn wifi_channel(mhz: u32) -> Option<u32> {
    match mhz {
        2484 => Some(14),
        2412..=2472 => Some((mhz - 2407) / 5),
        5160..=5885 => Some((mhz - 5000) / 5),
        5955..=7115 => Some((mhz - 5950) / 5),
        _ => None,
    }
}

/// The current Wi-Fi association of an adapter. SSID and BSSID can need location permission.
#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct WifiInfo {
    /// Network name.
    pub ssid: Option<String>,
    /// Access point address.
    pub bssid: Option<String>,
    /// Signal quality, 0 to 100.
    pub signal_pct: Option<u8>,
    /// Signal strength in dBm.
    pub rssi_dbm: Option<i16>,
    /// Radio band.
    pub band: Option<WifiBand>,
    /// Channel number.
    pub channel: Option<u32>,
    /// Centre frequency in MHz.
    pub frequency_mhz: Option<u32>,
    /// Standard such as "802.11ax (Wi-Fi 6)".
    pub phy: Option<String>,
    /// Security such as "WPA3-Personal".
    pub security: Option<String>,
    /// Receive rate in Mbit/s.
    pub rx_rate_mbps: Option<u32>,
    /// Transmit rate in Mbit/s.
    pub tx_rate_mbps: Option<u32>,
}

/// Everything about one adapter that is not a counter. Read about every 5 seconds.
#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct IfDetail {
    /// Same id as `IfTotals`.
    pub id: String,
    /// Name shown to the user.
    pub name: String,
    /// Driver description, such as "Intel(R) Wi-Fi 6E AX211".
    pub description: String,
    /// Link kind.
    pub kind: Option<IfKind>,
    /// The link is up.
    pub up: bool,
    /// Hardware address.
    pub mac: Option<String>,
    /// Largest packet in bytes.
    pub mtu: Option<u32>,
    /// Receive link speed in bits per second.
    pub rx_speed_bps: Option<u64>,
    /// Transmit link speed in bits per second.
    pub tx_speed_bps: Option<u64>,
    /// IPv4 addresses with prefix, such as "192.168.1.20/24".
    pub ipv4: Vec<String>,
    /// IPv6 addresses.
    pub ipv6: Vec<String>,
    /// Default gateways.
    pub gateways: Vec<String>,
    /// DNS servers.
    pub dns: Vec<String>,
    /// Addresses come from DHCP.
    pub dhcp: Option<bool>,
    /// DNS suffix.
    pub dns_suffix: Option<String>,
    /// Wi-Fi association, for wireless adapters.
    pub wifi: Option<WifiInfo>,
}
