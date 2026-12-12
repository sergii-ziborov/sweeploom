//! Lines of `log stream --style ndjson` about Wi-Fi deauthentication and disassociation. A tolerant
//! hand-written matcher (no regex crate): the wording changes between macOS releases, and the
//! access point is often `<private>`. Pure and cfg-free.

use super::{Frame, Mac};

/// The predicate of `log stream`: Wi-Fi subsystems and daemons, deauth and disassoc messages.
pub(crate) const PREDICATE: &str = "(subsystem BEGINSWITH \"com.apple.wifi\" OR process IN {\"airportd\", \"wifid\"} \
     OR (process == \"kernel\" AND sender CONTAINS[c] \"80211\")) \
     AND (eventMessage CONTAINS[c] \"deauth\" OR eventMessage CONTAINS[c] \"disassoc\")";

/// What one line says.
#[derive(Clone, Debug, PartialEq, Eq)]
pub(crate) struct Hit {
    /// Which frame.
    pub frame: Frame,
    /// The 802.11 reason, when the line has one.
    pub reason: Option<u16>,
    /// The access point, when the line shows it.
    pub mac: Option<Mac>,
}

/// The string value of `"key":"..."` in one JSON line, with the common escapes undone.
pub(crate) fn json_str(line: &str, key: &str) -> Option<String> {
    let open = format!("\"{key}\"");
    let at = line.find(&open)? + open.len();
    let rest = line[at..]
        .trim_start()
        .strip_prefix(':')?
        .trim_start()
        .strip_prefix('"')?;
    let mut out = String::new();
    let mut chars = rest.chars();
    while let Some(c) = chars.next() {
        match c {
            '"' => return Some(out),
            '\\' => match chars.next()? {
                'n' | 't' => out.push(' '),
                other => out.push(other),
            },
            c => out.push(c),
        }
    }
    None
}

/// The first number after `reason`, allowing `reason 7`, `reason: 7`, `reason=7`,
/// `reason code: 8` and `reasonCode=8`.
fn reason_of(lower: &str) -> Option<u16> {
    let mut from = 0;
    while let Some(at) = lower[from..].find("reason") {
        let mut rest = &lower[from + at + "reason".len()..];
        rest = rest.trim_start_matches(['_', ' ']);
        rest = rest.strip_prefix("code").unwrap_or(rest);
        rest = rest.trim_start_matches([' ', ':', '=', '(', '#']);
        let digits: String = rest.chars().take_while(char::is_ascii_digit).collect();
        if let Ok(code) = digits.parse() {
            return Some(code);
        }
        from += at + 1;
    }
    None
}

fn hex(byte: &str) -> Option<u8> {
    (byte.len() == 2).then_some(())?;
    u8::from_str_radix(byte, 16).ok()
}

/// The first `xx:xx:xx:xx:xx:xx` in the text.
fn mac_of(text: &str) -> Option<Mac> {
    let bytes = text.as_bytes();
    (0..bytes.len().saturating_sub(16)).find_map(|at| {
        let slice = text.get(at..at + 17)?;
        let parts: Vec<&str> = slice.split(':').collect();
        let edge = |i: usize| {
            bytes
                .get(i)
                .is_some_and(|b| b.is_ascii_hexdigit() || *b == b':')
        };
        if parts.len() != 6 || (at > 0 && edge(at - 1)) || edge(at + 17) {
            return None;
        }
        let mut mac = [0; 6];
        for (slot, part) in mac.iter_mut().zip(parts) {
            *slot = hex(part)?;
        }
        Some(Mac(mac))
    })
}

/// Parse one ndjson line. `None` for lines that are not about a deauth or a disassoc.
pub(crate) fn parse(line: &str) -> Option<Hit> {
    let message = json_str(line, "eventMessage")?;
    let lower = message.to_ascii_lowercase();
    let frame = match (lower.find("deauth"), lower.find("disassoc")) {
        (Some(d), Some(a)) if a < d => Frame::Disassoc,
        (Some(_), _) => Frame::Deauth,
        (None, Some(_)) => Frame::Disassoc,
        (None, None) => return None,
    };
    Some(Hit {
        frame,
        reason: reason_of(&lower),
        mac: mac_of(&message),
    })
}

/// `log` refused the account, or exited: the reason the Rules tab shows.
pub(crate) fn refused(stderr: &str) -> bool {
    let lower = stderr.to_ascii_lowercase();
    lower.contains("must be admin") || lower.contains("not permitted") || lower.contains("denied")
}

#[cfg(test)]
#[path = "../tests_mac_log.rs"]
mod tests;
