//! The words of `net.wifi_deauth`: titles state what was observed; the detail calls the attack
//! "possible" (Windows, macOS without frames) or "likely" (frames seen), never "confirmed".

use sweeploom_watchos::wifi::{Backend, Mac, Pmf, Security, reason_text};

use super::facts::backend_word;
use super::judge::Judge;
use super::model::{Fired, Shape};
use super::nets::net_key;
use super::{WifiFacts, facts};
use crate::watch::finding::{BLIND_ACTOR, BLIND_NAMES, BLIND_REASON, Finding};
use crate::watch::types::Actor;

/// The rule.
pub(super) const RULE: &str = "net.wifi_deauth";

/// What Windows cannot say, added to every Windows detail.
pub(super) const WINDOWS: &str = "Windows does not report who ended the connection or the 802.11 \
     reason, so a router restart or driver fault looks the same.";

/// Security in the words people see on their router.
pub(crate) const fn security_text(security: Security) -> &'static str {
    match security {
        Security::Open => "Open",
        Security::Wep => "WEP",
        Security::WpaTkip => "WPA (TKIP)",
        Security::Wpa2Personal => "WPA2-Personal",
        Security::Wpa2Enterprise => "WPA2-Enterprise",
        Security::Owe => "OWE",
        Security::Wpa3Transition => "WPA3/WPA2 transition",
        Security::Wpa3Personal => "WPA3-Personal",
        Security::Wpa3Enterprise => "WPA3-Enterprise",
        Security::Unknown => "not reported",
    }
}

/// Frame protection in words.
pub(crate) const fn pmf_text(pmf: Pmf) -> &'static str {
    match pmf {
        Pmf::Required => "Required",
        Pmf::Capable => "Capable",
        Pmf::Off => "Off",
        Pmf::Unknown => "Unknown",
    }
}

fn mac_text(mac: Option<Mac>) -> String {
    mac.map_or_else(|| "the access point".to_owned(), |m| m.to_string())
}

fn reason_words(reason: Option<u16>) -> String {
    reason.map_or_else(String::new, |r| {
        format!(" (reason {r}: {})", reason_text(r))
    })
}

fn title(f: &Fired, ssid: &str) -> String {
    let (n, m) = (f.n, f.mins);
    match f.shape {
        Shape::Unprot => format!(
            "Unprotected deauthentication frames claiming to be from {} were rejected ({n} in 1 min)",
            mac_text(f.bssid)
        ),
        Shape::Frames => format!(
            "Deauthentication frames from {} disconnected this computer {n} times in {m} min{}",
            mac_text(f.bssid),
            reason_words(f.reason)
        ),
        Shape::Monitor => format!(
            "{n} deauthentication frames for this network in 10 s (monitor interface {})",
            f.link.iface
        ),
        Shape::Drops => format!("Wi-Fi '{ssid}' dropped {n} times in {m} min with a good signal"),
        // Windows cannot tell a driver fault from a forced drop, so it never claims "forced".
        Shape::Twin => match (f.security, twin_cut()) {
            (Some((before, after)), cut) if before != after => format!(
                "After {cut} this computer joined '{ssid}' with weaker security ({} to {})",
                security_text(before),
                security_text(after)
            ),
            (Some(_), cut) => format!(
                "After {cut} this computer joined '{ssid}' with weaker security (frame protection Required to Off)"
            ),
            (None, cut) => format!(
                "After {cut} this computer joined '{ssid}' through an access point it never used before"
            ),
        },
        Shape::NoPmf => format!("'{ssid}' does not use management frame protection (802.11w)"),
    }
}

const fn twin_cut() -> &'static str {
    if cfg!(windows) {
        "an unexplained disconnect"
    } else {
        "a forced disconnect"
    }
}

fn detail(f: &Fired, windows: bool) -> Vec<String> {
    let pmf = match f.link.pmf {
        Pmf::Off => {
            "Frame protection is off on this network, so anyone nearby can forge these frames."
        }
        Pmf::Required => {
            "Frame protection is required here, so a protected frame really came from the access point."
        }
        _ => {
            "A frame claiming to come from the access point can be forged unless frame protection is on."
        }
    };
    let mut lines = match f.shape {
        Shape::Unprot => vec![
            "Frame protection rejected them, so the connection held. Someone nearby is likely sending forged disconnect frames.".to_owned(),
        ],
        Shape::Frames => vec![
            "Deauthentication frames detected. A deauthentication attack is likely if you did not restart or reconfigure the router.".to_owned(),
            pmf.to_owned(),
        ],
        Shape::Monitor => vec!["A deauthentication attack on this network is likely.".to_owned()],
        Shape::Drops => vec![
            "A possible deauthentication attack: the link dropped with a good signal and nothing on this computer ended it.".to_owned(),
        ],
        Shape::Twin => {
            let mut out = vec!["A possible fake access point: it answered with the network's name right after a forced disconnect.".to_owned()];
            if f.local_twin {
                out.push("The new access point address is locally administered, while every known one has a manufacturer address.".to_owned());
            }
            out
        }
        Shape::NoPmf => vec![
            "Forged disconnect frames work on this network. If the router is yours, turn on WPA3 or Protected Management Frames (802.11w).".to_owned(),
        ],
    };
    if windows {
        lines.push(WINDOWS.to_owned());
    }
    lines
}

fn pmf_from(pmf: Pmf, security: Option<Security>, backend: Option<Backend>) -> &'static str {
    let wpa3 = matches!(
        security,
        Some(Security::Wpa3Personal | Security::Wpa3Enterprise)
    );
    match (pmf, backend) {
        (Pmf::Unknown, _) => facts::PMF_FROM[3],
        (_, Some(Backend::LinuxNl80211 | Backend::LinuxNl80211Monitor)) => facts::PMF_FROM[1],
        (_, Some(Backend::MacCoreWlan | Backend::MacCoreWlanLog)) if wpa3 => facts::PMF_FROM[2],
        _ => facts::PMF_FROM[0],
    }
}

/// The card's rows as evidence lines, so Copy report carries them.
pub(super) fn card_lines(facts: &WifiFacts) -> Vec<String> {
    let name = facts.ssid.as_deref().unwrap_or("name hidden");
    let backend = facts.backend.map_or("not started", backend_word);
    let mut out = vec![format!("Network: {name} on {} ({backend})", facts.iface)];
    if let Some(before) = &facts.bssid_before {
        let local = if facts.before_local {
            ", locally administered"
        } else {
            ""
        };
        out.push(format!("Access point before: {before}{local}"));
    }
    if let Some(after) = &facts.bssid_after {
        out.push(format!("Access point after: {after}"));
    }
    let word = |s: Option<Security>| s.map_or("not reported", security_text);
    let security = match facts.security_after {
        Some(after) => format!(
            "{} to {}",
            word(facts.security_before),
            security_text(after)
        ),
        None => word(facts.security_before).to_owned(),
    };
    let pmf = pmf_text(facts.pmf);
    out.push(format!(
        "Security: {security}; frame protection {pmf} ({})",
        facts.pmf_from
    ));
    let drops: Vec<String> = (facts.disconnects.iter().rev().take(3))
        .map(|d| {
            let reason = d
                .reason
                .map_or_else(String::new, |r| format!(", reason {r}"));
            format!("{}{reason}", facts::cause_word(d.cause))
        })
        .collect();
    if !drops.is_empty() {
        out.push(format!("Last disconnects: {}", drops.join(", ")));
    }
    out
}

/// The finding and the card of one fired shape.
pub(super) fn report(f: &Fired, judge: &Judge) -> (Finding, WifiFacts) {
    let backend = judge.backend();
    let windows = backend == Some(Backend::WindowsWlan);
    let no_reasons = windows || backend == Some(Backend::MacCoreWlan);
    let label = f.link.ssid.as_ref().map(ToString::to_string);
    let shown = label.clone().unwrap_or_else(|| "this network".to_owned());
    let key = f
        .link
        .ssid
        .as_ref()
        .map_or_else(|| f.link.iface.as_bytes().to_vec(), |s| s.0.clone());
    let mut hidden = Vec::new();
    if no_reasons {
        hidden.push(BLIND_REASON);
    }
    if label.is_none() || judge.names_hidden {
        hidden.push(BLIND_NAMES);
    }
    let facts = WifiFacts {
        ssid: label,
        iface: f.link.iface.clone(),
        backend,
        bssid_before: f.bssid.map(|m| m.to_string()),
        before_local: f.bssid.is_some_and(Mac::locally_administered),
        bssid_after: f.after.map(|m| m.to_string()),
        security_before: f.security.map(|s| s.0).or(f.link.security),
        security_after: f.security.map(|s| s.1),
        pmf: f.link.pmf,
        pmf_from: pmf_from(f.link.pmf, f.link.security, backend),
        disconnects: judge.history.clone(),
        hidden: hidden.clone(),
    };
    let mut lines = detail(f, windows);
    lines.extend(card_lines(&facts));
    let target = format!("{shown}#{}", f.shape.id());
    let mut finding = Finding::unknown(RULE, f.severity, target, title(f, &shown))
        .evidence(crate::watch::memory::ms(f.at).to_string(), joined(&lines));
    finding.actor = Actor {
        name: format!("Wi-Fi '{shown}'"),
        exe: None,
    };
    finding.actor_key = format!("wifi:{}", net_key(&key));
    finding.blind.retain(|b| *b != BLIND_ACTOR);
    for line in hidden {
        finding = finding.blind(line);
    }
    (finding, facts)
}

/// Sentences follow each other; short facts are separated by `; `.
fn joined(lines: &[String]) -> String {
    let mut out = String::new();
    for line in lines {
        if !out.is_empty() {
            out.push_str(if out.ends_with('.') { " " } else { "; " });
        }
        out.push_str(line);
    }
    out
}
