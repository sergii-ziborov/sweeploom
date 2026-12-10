//! The 802.11 reason-code text (B.6 of the spec).

/// Plain words for an 802.11 reason code.
#[must_use]
pub fn reason_text(code: u16) -> &'static str {
    match code {
        1 => "Unspecified",
        2 => "Previous authentication no longer valid",
        3 => "Leaving (the access point is restarting or shutting down)",
        4 => "Inactivity",
        5 => "Access point cannot handle more stations",
        6 => "Class 2 frame from a station that is not authenticated",
        7 => {
            "Class 3 frame from a station that is not associated (also the default of common deauth tools)"
        }
        8 => "Leaving the network",
        9 => "Not authenticated",
        14 => "Message integrity failure",
        15 => "4-way handshake timeout",
        16 => "Group key handshake timeout",
        17..=22 => "Security element mismatch",
        23 => "802.1X authentication failed",
        24 => "Cipher rejected by policy",
        34 => "Too many frames not acknowledged (poor channel)",
        _ => "Other reason",
    }
}
