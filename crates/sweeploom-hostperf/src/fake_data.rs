//! The fake machine's fixed facts: model, caches, RAM modules, adapters and the Wi-Fi link.

use crate::{
    CacheInfo, CacheKind, CpuStatic, HostStatic, IfDetail, IfKind, RamInfo, RamModule, WifiBand,
    WifiInfo, wifi_channel,
};

/// One gibibyte.
pub const GIB: u64 = 1 << 30;
/// Adapter ids of the fake machine.
pub const WIFI_ID: &str = "{6F1E0A21-3C7B-4D55-9A0E-1B2C3D4E5F60}";
/// See [`WIFI_ID`].
pub const ETH_ID: &str = "{A0B1C2D3-E4F5-4617-8899-AABBCCDDEEFF}";
/// The two GPU adapters.
pub const GPU_LUIDS: [&str; 2] = ["0x00000000_0x0000C3F2", "0x00000000_0x0000D1A0"];
/// The NPU.
pub const NPU_LUID: &str = "0x00000000_0x000113E6";
/// System memory the integrated GPU and the NPU may use: 31.5 GiB.
pub const SHARED_TOTAL: u64 = 33_812_275_200;
/// Memory set aside for the integrated GPU at boot: 128 MiB.
pub const IGPU_RESERVED: u64 = 134_217_728;
/// Names of the fake adapters.
pub const IGPU_NAME: &str = "Intel(R) Arc(TM) Graphics";
/// See [`IGPU_NAME`].
pub const DGPU_NAME: &str = "NVIDIA GeForce RTX 4060 Laptop GPU";
/// See [`IGPU_NAME`].
pub const NPU_NAME: &str = "Intel(R) AI Boost";

fn cache(level: u8, kind: CacheKind, size_kib: u32, count: u32) -> CacheInfo {
    CacheInfo {
        level,
        kind,
        size_kib,
        count,
        ways: Some(12),
        line_bytes: Some(64),
    }
}

/// Model, topology and caches: 4 performance and 12 efficiency cores.
#[must_use]
pub fn cpu() -> CpuStatic {
    CpuStatic {
        model: "Fake Core Ultra 7 155H".to_owned(),
        vendor: Some("GenuineIntel".to_owned()),
        arch: "x86_64".to_owned(),
        packages: 1,
        physical_cores: 16,
        logical_cores: 16,
        performance_cores: Some(4),
        efficiency_cores: Some(12),
        numa_nodes: Some(1),
        caches: vec![
            cache(1, CacheKind::Data, 48, 4),
            cache(1, CacheKind::Data, 32, 12),
            cache(1, CacheKind::Instruction, 64, 4),
            cache(1, CacheKind::Instruction, 64, 12),
            cache(2, CacheKind::Unified, 2048, 4),
            cache(2, CacheKind::Unified, 4096, 3),
            cache(3, CacheKind::Unified, 24_576, 1),
        ],
    }
}

fn module(slot: &str) -> RamModule {
    RamModule {
        locator: slot.to_owned(),
        size: 16 * GIB,
        speed_mts: Some(5600),
        configured_mts: Some(5600),
        manufacturer: Some("Example Memory".to_owned()),
        part: Some("EX16G56S".to_owned()),
    }
}

/// Two 16 GiB DDR5 SODIMMs in a two-slot board.
#[must_use]
pub fn ram() -> RamInfo {
    RamInfo {
        installed: Some(32 * GIB),
        slots_total: Some(2),
        slots_used: Some(2),
        kind: Some("DDR5".to_owned()),
        form: Some("SODIMM".to_owned()),
        ecc: Some(false),
        modules: vec![module("DIMM A1"), module("DIMM B1")],
    }
}

/// Everything static.
#[must_use]
pub fn host() -> HostStatic {
    HostStatic {
        cpu: cpu(),
        ram: ram(),
        os: Some("Windows 11 Enterprise 26300".to_owned()),
    }
}

/// The Wi-Fi association: 5 GHz channel 36, WPA3.
#[must_use]
pub fn wifi() -> WifiInfo {
    let mhz = 5180;
    WifiInfo {
        ssid: Some("Example-Net".to_owned()),
        bssid: Some("00:11:22:33:44:55".to_owned()),
        signal_pct: Some(78),
        rssi_dbm: Some(-58),
        band: WifiBand::from_mhz(mhz),
        channel: wifi_channel(mhz),
        frequency_mhz: Some(mhz),
        phy: Some("802.11ax (Wi-Fi 6)".to_owned()),
        security: Some("WPA3-Personal".to_owned()),
        rx_rate_mbps: Some(1201),
        tx_rate_mbps: Some(960),
    }
}

/// Wi-Fi and Ethernet with addresses, gateways and DNS.
#[must_use]
pub fn adapters() -> Vec<IfDetail> {
    vec![
        IfDetail {
            id: WIFI_ID.to_owned(),
            name: "Wi-Fi".to_owned(),
            description: "Intel(R) Wi-Fi 6E AX211 160MHz".to_owned(),
            kind: Some(IfKind::Wifi),
            up: true,
            mac: Some("AA:BB:CC:00:11:22".to_owned()),
            mtu: Some(1500),
            rx_speed_bps: Some(1_200_000_000),
            tx_speed_bps: Some(960_000_000),
            ipv4: vec!["192.168.1.20/24".to_owned()],
            ipv6: vec!["fe80::1234:5678:9abc:def0/64".to_owned()],
            gateways: vec!["192.168.1.1".to_owned()],
            dns: vec!["192.168.1.1".to_owned(), "1.1.1.1".to_owned()],
            dhcp: Some(true),
            dns_suffix: Some("lan".to_owned()),
            wifi: Some(wifi()),
        },
        IfDetail {
            id: ETH_ID.to_owned(),
            name: "Ethernet".to_owned(),
            description: "Realtek PCIe 2.5GbE Family Controller".to_owned(),
            kind: Some(IfKind::Ethernet),
            up: true,
            mac: Some("AA:BB:CC:33:44:55".to_owned()),
            mtu: Some(1500),
            rx_speed_bps: Some(1_000_000_000),
            tx_speed_bps: Some(1_000_000_000),
            ipv4: vec!["10.0.0.5/24".to_owned()],
            ipv6: Vec::new(),
            gateways: vec!["10.0.0.1".to_owned()],
            dns: vec!["10.0.0.1".to_owned()],
            dhcp: Some(false),
            dns_suffix: None,
            wifi: None,
        },
    ]
}
