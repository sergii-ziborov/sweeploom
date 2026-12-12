//! 802.11 parsing: management frames, information elements, the RSN element and the radiotap
//! header. Pure and cfg-free: every OS runs these tests.

use super::{Frame, Mac, Pmf, Security, Ssid};

/// Frame control byte 0 (type and subtype, version bits clear) of a deauthentication frame.
pub(crate) const FC_DEAUTH: u8 = 0xC0;
/// The same for a disassociation frame.
pub(crate) const FC_DISASSOC: u8 = 0xA0;
/// The protected bit of frame control byte 1.
const FC_PROTECTED: u8 = 0x40;
/// Length of the management header.
const HEADER: usize = 24;
/// CCMP/GCMP header after the management header of a protected frame.
const CRYPTO_HEADER: usize = 8;
/// Element ids.
const IE_SSID: u8 = 0;
const IE_RSN: u8 = 48;
const IE_VENDOR: u8 = 221;
/// RSN capabilities bits.
const MFPR: u16 = 1 << 6;
const MFPC: u16 = 1 << 7;

/// A deauthentication or disassociation frame.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(crate) struct Mgmt {
    /// Which frame.
    pub frame: Frame,
    /// Destination.
    pub da: Mac,
    /// Sender.
    pub sa: Mac,
    /// Access point.
    pub bssid: Mac,
    /// Reason code, when the body is long enough.
    pub reason: Option<u16>,
    /// The protected bit was set.
    pub protected: bool,
}

fn mac_at(buf: &[u8], at: usize) -> Option<Mac> {
    let bytes: [u8; 6] = buf.get(at..at + 6)?.try_into().ok()?;
    Some(Mac(bytes))
}

fn le16(buf: &[u8], at: usize) -> Option<u16> {
    Some(u16::from_le_bytes(buf.get(at..at + 2)?.try_into().ok()?))
}

/// Parse a deauthentication or disassociation frame. `None` for any other frame or a frame
/// shorter than the management header; a body too short for the reason gives `reason: None`.
pub(crate) fn mgmt(frame: &[u8]) -> Option<Mgmt> {
    if frame.len() < HEADER {
        return None;
    }
    let kind = match frame[0] & 0xFC {
        FC_DEAUTH => Frame::Deauth,
        FC_DISASSOC => Frame::Disassoc,
        _ => return None,
    };
    let protected = frame[1] & FC_PROTECTED != 0;
    let body = if protected {
        HEADER + CRYPTO_HEADER
    } else {
        HEADER
    };
    Some(Mgmt {
        frame: kind,
        da: mac_at(frame, 4)?,
        sa: mac_at(frame, 10)?,
        bssid: mac_at(frame, 16)?,
        reason: le16(frame, body),
        protected,
    })
}

/// Length of the radiotap header in front of a captured frame (`it_len`, little endian).
pub(crate) fn radiotap_len(buf: &[u8]) -> Option<usize> {
    if buf.first() != Some(&0) {
        return None;
    }
    let len = usize::from(le16(buf, 2)?);
    (8..=buf.len()).contains(&len).then_some(len)
}

/// The information elements of a buffer: `(id, body)`, stopping at a truncated element.
pub(crate) fn elements(mut buf: &[u8]) -> Vec<(u8, &[u8])> {
    let mut out = Vec::new();
    while buf.len() >= 2 {
        let (id, len) = (buf[0], usize::from(buf[1]));
        let Some(body) = buf.get(2..2 + len) else {
            break;
        };
        out.push((id, body));
        buf = &buf[2 + len..];
    }
    out
}

/// The SSID element, when present (up to 32 bytes).
pub(crate) fn ssid(ies: &[u8]) -> Option<Ssid> {
    elements(ies)
        .into_iter()
        .find(|(id, body)| *id == IE_SSID && body.len() <= 32)
        .map(|(_, body)| Ssid(body.to_vec()))
}

/// The key management suites (`00-0F-AC:n`) and the capabilities of an RSN element body.
fn rsn_body(body: &[u8]) -> Option<(Vec<u8>, u16)> {
    // version (2), group cipher (4), pairwise count (2) and suites.
    let pairwise = usize::from(le16(body, 6)?);
    let akm_at = 8 + 4 * pairwise;
    let akm_count = usize::from(le16(body, akm_at)?);
    let mut akms = Vec::with_capacity(akm_count);
    for n in 0..akm_count {
        let suite = body.get(akm_at + 2 + 4 * n..akm_at + 6 + 4 * n)?;
        if suite[..3] == [0x00, 0x0F, 0xAC] {
            akms.push(suite[3]);
        }
    }
    let caps = le16(body, akm_at + 2 + 4 * akm_count).unwrap_or(0);
    Some((akms, caps))
}

fn security_of(akms: &[u8]) -> Security {
    let has = |list: &[u8]| akms.iter().any(|a| list.contains(a));
    let sae = has(&[8, 9, 24, 25]);
    let psk = has(&[2, 4, 6]);
    if has(&[11, 12]) {
        Security::Wpa3Enterprise
    } else if sae && psk {
        Security::Wpa3Transition
    } else if sae {
        Security::Wpa3Personal
    } else if has(&[18]) {
        Security::Owe
    } else if has(&[1, 3, 5]) {
        Security::Wpa2Enterprise
    } else if psk {
        Security::Wpa2Personal
    } else {
        Security::Unknown
    }
}

/// Security and frame protection from the elements of a beacon, a probe response or our own
/// association request. No RSN element: `Open` (or `WpaTkip` with the old WPA element).
pub(crate) fn rsn(ies: &[u8]) -> (Security, Pmf) {
    let elements = elements(ies);
    if let Some((_, body)) = elements.iter().find(|(id, _)| *id == IE_RSN) {
        let Some((akms, caps)) = rsn_body(body) else {
            return (Security::Unknown, Pmf::Unknown);
        };
        let pmf = if caps & MFPR != 0 {
            Pmf::Required
        } else if caps & MFPC != 0 {
            Pmf::Capable
        } else {
            Pmf::Off
        };
        return (security_of(&akms), pmf);
    }
    let wpa = elements
        .iter()
        .any(|(id, body)| *id == IE_VENDOR && body.starts_with(&[0x00, 0x50, 0xF2, 0x01]));
    if wpa {
        (Security::WpaTkip, Pmf::Off)
    } else {
        (Security::Open, Pmf::Off)
    }
}

#[cfg(test)]
#[path = "../tests_ieee.rs"]
mod tests;
