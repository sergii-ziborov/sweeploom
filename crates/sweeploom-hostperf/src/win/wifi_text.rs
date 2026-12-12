//! Plain names for WLAN API codes and the channel plan. Pure, tested on every platform.

/// "802.11ax (Wi-Fi 6)" and the like from `DOT11_PHY_TYPE`.
#[must_use]
pub fn phy_name(code: i32) -> Option<&'static str> {
    Some(match code {
        4 => "802.11a",
        5 => "802.11b",
        6 => "802.11g",
        7 => "802.11n (Wi-Fi 4)",
        8 => "802.11ac (Wi-Fi 5)",
        9 => "802.11ad",
        10 => "802.11ax (Wi-Fi 6/6E)",
        11 => "802.11be (Wi-Fi 7)",
        _ => return None,
    })
}

/// "WPA3-Personal" and the like from `DOT11_AUTH_ALGORITHM`.
#[must_use]
pub fn auth_name(code: i32) -> Option<&'static str> {
    Some(match code {
        1 => "Open",
        2 => "Shared key",
        3 => "WPA-Enterprise",
        4 => "WPA-Personal",
        6 => "WPA2-Enterprise",
        7 => "WPA2-Personal",
        8 | 11 => "WPA3-Enterprise",
        9 => "WPA3-Personal",
        10 => "Enhanced Open (OWE)",
        _ => return None,
    })
}

/// Centre frequency of a channel. Channels 1 to 14 are taken as 2.4 GHz and 32 to 177 as 5 GHz;
/// the 6 GHz plan reuses low numbers, so a 6 GHz link shows its channel without a frequency.
#[must_use]
pub const fn channel_mhz(channel: u32) -> Option<u32> {
    match channel {
        14 => Some(2484),
        1..=13 => Some(2407 + channel * 5),
        32..=177 => Some(5000 + channel * 5),
        _ => None,
    }
}

/// `AA:BB:CC:DD:EE:FF` of a BSSID; `None` when all zero.
#[must_use]
pub fn bssid_text(bytes: &[u8; 6]) -> Option<String> {
    super::calc::mac_text(bytes)
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::{WifiBand, wifi_channel};

    #[test]
    fn codes_read_plainly() {
        assert_eq!(phy_name(10), Some("802.11ax (Wi-Fi 6/6E)"));
        assert_eq!(phy_name(99), None);
        assert_eq!(auth_name(9), Some("WPA3-Personal"));
        assert_eq!(auth_name(7), Some("WPA2-Personal"));
        assert_eq!(auth_name(0), None);
    }

    #[test]
    fn channels_map_to_frequencies_and_back() {
        assert_eq!(channel_mhz(6), Some(2437));
        assert_eq!(channel_mhz(14), Some(2484));
        assert_eq!(channel_mhz(36), Some(5180));
        assert_eq!(channel_mhz(200), None);
        for channel in [1, 6, 11, 36, 149] {
            let mhz = channel_mhz(channel).unwrap();
            assert_eq!(wifi_channel(mhz), Some(channel));
            assert!(WifiBand::from_mhz(mhz).is_some());
        }
        assert_eq!(bssid_text(&[0; 6]), None);
        assert_eq!(
            bssid_text(&[0, 0x11, 0x22, 0x33, 0x44, 0x55]).as_deref(),
            Some("00:11:22:33:44:55")
        );
    }
}
