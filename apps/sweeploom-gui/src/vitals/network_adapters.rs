//! Network › Adapters: one block per adapter with its traffic now, link speed, addresses, gateway,
//! DNS, DHCP, MAC and MTU, and for Wi-Fi the network, signal, band, channel, standard and rates.

use eframe::egui;
use sweeploom_hostperf::{IfDetail, WifiInfo};

use super::kit::{self, Fact, fact, group};
use super::network::{kind_word, link};
use crate::app::SweepLoomApp;
use crate::theme::Tone;

fn or_dash(v: Option<String>) -> String {
    v.unwrap_or_else(|| "—".into())
}

fn link_facts(rows: &mut Vec<Fact>, a: &IfDetail, rate: (f64, f64)) {
    let kind = a.kind.map_or("—", kind_word);
    let state = if a.up { "connected" } else { "down" };
    rows.push(group(&format!("{} · {kind} · {state}", a.name)));
    rows.push(fact(
        "Adapter",
        a.description.clone(),
        "The hardware or driver behind this connection.",
    ));
    rows.push(fact(
        "Now",
        format!("{} down · {} up", kit::rate(rate.0), kit::rate(rate.1)),
        "Current traffic over this adapter.",
    ));
    let speed = if a.rx_speed_bps == a.tx_speed_bps {
        link(a.rx_speed_bps)
    } else {
        format!(
            "{} down · {} up",
            link(a.rx_speed_bps),
            link(a.tx_speed_bps)
        )
    };
    rows.push(fact(
        "Link speed",
        speed,
        "What the link negotiated; real throughput is lower.",
    ));
}

fn address_facts(rows: &mut Vec<Fact>, a: &IfDetail) {
    for addr in &a.ipv4 {
        rows.push(fact(
            "IPv4 address",
            addr.clone(),
            "This machine's address on that network, with the network size.",
        ));
    }
    for addr in &a.ipv6 {
        rows.push(fact(
            "IPv6 address",
            addr.clone(),
            "The newer, longer address form; link-local ones start with fe80.",
        ));
    }
    rows.push(fact(
        "Gateway",
        a.gateways.join(", "),
        "The router traffic leaves through.",
    ));
    rows.push(fact(
        "DNS servers",
        a.dns.join(", "),
        "Who turns names into addresses for this adapter.",
    ));
    let dhcp = match a.dhcp {
        Some(true) => "automatic (DHCP)",
        Some(false) => "manual",
        None => "—",
    };
    rows.push(fact(
        "DHCP · DNS suffix",
        format!("{dhcp} · {}", or_dash(a.dns_suffix.clone())),
        "How the address was assigned, and the local domain.",
    ));
    rows.push(fact(
        "MAC · MTU",
        format!(
            "{} · {}",
            or_dash(a.mac.clone()),
            a.mtu.map_or("—".into(), |m| m.to_string())
        ),
        "Hardware address, and the largest packet the link carries.",
    ));
}

fn wifi_facts(rows: &mut Vec<Fact>, w: &WifiInfo) {
    let ssid = w
        .ssid
        .clone()
        .unwrap_or_else(|| "hidden by location privacy".into());
    rows.push(fact(
        "Network (SSID)",
        ssid,
        "The Wi-Fi network name. The OS hides it unless location access is on.",
    ));
    let signal = format!(
        "{} · {}",
        w.signal_pct.map_or("—".into(), |s| format!("{s} %")),
        w.rssi_dbm.map_or("—".into(), |r| format!("{r} dBm"))
    );
    rows.push(Fact {
        tone: if w.signal_pct.is_some_and(|s| s < 40) {
            Tone::Caution
        } else {
            Tone::Neutral
        },
        ..fact(
            "Signal",
            signal,
            "Above -60 dBm is strong, below -75 dBm drops speed.",
        )
    });
    rows.push(fact(
        "Band · channel",
        format!(
            "{} · {} · {}",
            w.band.map_or("—".into(), |b| b.label().to_owned()),
            w.channel.map_or("—".into(), |c| format!("ch {c}")),
            w.frequency_mhz.map_or("—".into(), |f| format!("{f} MHz"))
        ),
        "5 and 6 GHz are faster and less crowded; 2.4 GHz reaches farther.",
    ));
    rows.push(fact(
        "Standard · security",
        format!(
            "{} · {}",
            or_dash(w.phy.clone()),
            or_dash(w.security.clone())
        ),
        "Wi-Fi generation and how the link is protected.",
    ));
    rows.push(fact(
        "Rate (rx / tx)",
        format!(
            "{} / {}",
            w.rx_rate_mbps.map_or("—".into(), |r| format!("{r} Mbit/s")),
            w.tx_rate_mbps.map_or("—".into(), |r| format!("{r} Mbit/s"))
        ),
        "The radio's current modulation rate.",
    ));
    rows.push(fact(
        "Access point",
        or_dash(w.bssid.clone()),
        "The radio you are connected to (BSSID).",
    ));
}

/// Every fact of one adapter.
pub(super) fn adapter_facts(rows: &mut Vec<Fact>, a: &IfDetail, rate: (f64, f64)) {
    link_facts(rows, a, rate);
    address_facts(rows, a);
    if let Some(w) = &a.wifi {
        wifi_facts(rows, w);
    }
}

pub(super) fn adapters(app: &mut SweepLoomApp, ui: &mut egui::Ui) {
    let Some(now) = app.vitals.latest() else {
        kit::empty(ui, "Collecting the first reading…");
        return;
    };
    if now.adapters.is_empty() {
        kit::empty(ui, "Adapter details load within five seconds of opening.");
        return;
    }
    let mut rows = Vec::new();
    for a in &now.adapters {
        let rate = app
            .vitals
            .extra
            .if_rates
            .get(&a.id)
            .copied()
            .unwrap_or_default();
        adapter_facts(&mut rows, a, rate);
    }
    rows.retain(|r| !(r.value.is_empty() && !r.help.is_empty()));
    kit::facts(ui, "vitals-net-adapters", &rows);
}
