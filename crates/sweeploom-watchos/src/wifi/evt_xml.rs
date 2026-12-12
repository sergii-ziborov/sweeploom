//! The WLAN-AutoConfig events 8001 (connected) and 8003 (disconnected), from the XML that
//! `EvtRender` gives. A tag scan, no XML crate: only `<Data Name='..'>` values are read. Pure and
//! cfg-free.

use super::{Event, Pmf, Security, Ssid};

/// What one event says.
#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub(crate) struct Facts {
    /// Event id.
    pub id: u32,
    /// `InterfaceDescription`: the interface name SweepLoom shows.
    pub iface: Option<String>,
    /// `SSID`.
    pub ssid: Option<String>,
    /// `ReasonCode` (8003).
    pub reason_code: Option<u32>,
    /// `Reason` (8003), in the system language.
    pub reason: Option<String>,
    /// `ConnectionId`.
    pub connection: Option<String>,
    /// `AuthenticationAlgorithm` (8001).
    pub auth: Option<String>,
    /// `CipherAlgorithm` (8001).
    pub cipher: Option<String>,
}

fn unescape(text: &str) -> String {
    text.replace("&lt;", "<")
        .replace("&gt;", ">")
        .replace("&quot;", "\"")
        .replace("&apos;", "'")
        .replace("&amp;", "&")
}

/// The text between two markers after `from`.
fn between<'a>(xml: &'a str, open: &str, close: &str) -> Option<&'a str> {
    let start = xml.find(open)? + open.len();
    let len = xml[start..].find(close)?;
    Some(&xml[start..start + len])
}

/// The value of `<Data Name='name'>value</Data>` (either quote).
pub(crate) fn data(xml: &str, name: &str) -> Option<String> {
    ['\'', '"'].into_iter().find_map(|q| {
        let open = format!("<Data Name={q}{name}{q}>");
        between(xml, &open, "</Data>").map(unescape)
    })
}

/// Parse one rendered event. `None` when it has no event id.
pub(crate) fn parse(xml: &str) -> Option<Facts> {
    let id = between(xml, "<EventID", "</EventID>")?;
    let id = id.rsplit('>').next()?.trim().parse().ok()?;
    let nonempty = |name: &str| data(xml, name).filter(|v| !v.is_empty());
    Some(Facts {
        id,
        iface: nonempty("InterfaceDescription"),
        ssid: nonempty("SSID"),
        reason_code: nonempty("ReasonCode").and_then(|v| v.parse().ok()),
        reason: nonempty("Reason"),
        connection: nonempty("ConnectionId"),
        auth: nonempty("AuthenticationAlgorithm"),
        cipher: nonempty("CipherAlgorithm"),
    })
}

/// Security from the words of `AuthenticationAlgorithm`.
pub(crate) fn security_of(auth: &str) -> Security {
    let a = auth.to_ascii_lowercase();
    let enterprise = a.contains("enterprise") || a.contains("802.1x");
    if a.contains("wpa3") && a.contains("transition") {
        Security::Wpa3Transition
    } else if a.contains("wpa3") && enterprise {
        Security::Wpa3Enterprise
    } else if a.contains("wpa3") || a.contains("sae") {
        Security::Wpa3Personal
    } else if a.contains("owe") {
        Security::Owe
    } else if a.contains("wpa2") && enterprise {
        Security::Wpa2Enterprise
    } else if a.contains("wpa2") || a.contains("rsna") {
        Security::Wpa2Personal
    } else if a.contains("wpa") {
        Security::WpaTkip
    } else if a.contains("wep") {
        Security::Wep
    } else if a.contains("open") {
        Security::Open
    } else {
        Security::Unknown
    }
}

/// The event SweepLoom passes on: 8003 fills the reason of the disconnect the judge is settling;
/// 8001 refines the security of the network just joined. The 11001 frame-protection field is
/// never read (it said false on every WPA3 association here).
pub(crate) fn event(facts: &Facts) -> Option<Event> {
    let iface = facts.iface.clone()?;
    match facts.id {
        8003 => Some(Event::Disconnected {
            iface,
            bssid: None,
            by_ap: None,
            reason: None,
            os_code: facts.reason_code,
            os_text: facts.reason.clone(),
        }),
        8001 => {
            let security = facts.auth.as_deref().map_or(Security::Unknown, security_of);
            let wpa3 = matches!(security, Security::Wpa3Personal | Security::Wpa3Enterprise);
            Some(Event::Connected {
                iface,
                ssid: facts.ssid.as_ref().map(|s| Ssid(s.as_bytes().to_vec())),
                bssid: None,
                security,
                pmf: if wpa3 { Pmf::Required } else { Pmf::Unknown },
            })
        }
        _ => None,
    }
}

#[cfg(test)]
#[path = "../tests_evt_xml.rs"]
mod tests;
