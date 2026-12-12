//! Byte-exact builders for the test fixtures: 802.11 frames and elements, radiotap headers and
//! nl80211 messages, laid out as in `uapi/linux/nl80211.h`, `netlink.h` and `genetlink.h`. The
//! `.bin` files under `tests/fixtures/` are these bytes, checked in (real captures are Q5).

use std::path::PathBuf;

use super::nl::Builder;
use super::nl80211::{attr, bss, cmd, sta};
use super::{Mac, fake};

/// The access point of the fixtures.
pub(crate) const AP: Mac = fake::AP;
/// This computer.
pub(crate) const OWN: Mac = fake::OWN;
/// The family id the fixtures use for nl80211.
pub(crate) const FAMILY: u16 = 0x1c;

/// One information element.
pub(crate) fn ie(id: u8, body: &[u8]) -> Vec<u8> {
    let mut out = vec![id, u8::try_from(body.len()).expect("short element")];
    out.extend_from_slice(body);
    out
}

/// An RSN element body with CCMP, the given key management suites and capabilities.
pub(crate) fn rsn_body(akms: &[u8], caps: u16) -> Vec<u8> {
    let mut out = vec![1, 0, 0x00, 0x0F, 0xAC, 4, 1, 0, 0x00, 0x0F, 0xAC, 4];
    out.extend_from_slice(&u16::try_from(akms.len()).expect("few suites").to_le_bytes());
    for akm in akms {
        out.extend_from_slice(&[0x00, 0x0F, 0xAC, *akm]);
    }
    out.extend_from_slice(&caps.to_le_bytes());
    out
}

/// SSID and RSN elements.
pub(crate) fn ies(ssid: &[u8], akms: &[u8], caps: u16) -> Vec<u8> {
    let mut out = ie(0, ssid);
    out.extend(ie(48, &rsn_body(akms, caps)));
    out
}

/// A deauthentication (`0xC0`) or disassociation (`0xA0`) frame.
pub(crate) fn frame(fc: u8, protected: bool, da: Mac, sa: Mac, bssid: Mac, reason: u16) -> Vec<u8> {
    let mut out = vec![fc, if protected { 0x40 } else { 0 }, 0x3a, 0x01];
    for mac in [da, sa, bssid] {
        out.extend_from_slice(&mac.0);
    }
    out.extend_from_slice(&[0x10, 0x00]);
    if protected {
        out.extend_from_slice(&[0x01, 0, 0, 0x20, 0, 0, 0, 0]);
    }
    out.extend_from_slice(&reason.to_le_bytes());
    out
}

/// A minimal radiotap header (`it_len` 12) in front of `frame`.
pub(crate) fn radiotap(frame: &[u8]) -> Vec<u8> {
    let mut out = vec![0, 0, 12, 0, 0x02, 0, 0, 0, 0x10, 0, 0, 0];
    out.extend_from_slice(frame);
    out
}

fn event(command: u8) -> Builder {
    let mut b = Builder::new(FAMILY, 0, 0, command, 1);
    b.u32(attr::WIPHY, 0).u32(attr::IFINDEX, 3);
    b
}

/// Every nl80211 fixture, by file name.
pub(crate) fn nl80211_fixtures() -> Vec<(&'static str, Vec<u8>)> {
    let deauth7 = frame(0xC0, false, OWN, AP, AP, 7);
    let own = frame(0xC0, false, AP, OWN, AP, 3);
    let disassoc8 = frame(0xA0, false, OWN, AP, AP, 8);
    let mut station = Builder::new(FAMILY, 2, 7, cmd::NEW_STATION, 1);
    let mut flags = Vec::new();
    flags.extend_from_slice(&(1u32 << sta::FLAG_MFP).to_le_bytes());
    flags.extend_from_slice(&(1u32 << sta::FLAG_MFP).to_le_bytes());
    station.u32(attr::IFINDEX, 3).bytes(attr::MAC, &AP.0);
    station.nest(attr::STA_INFO, |n| {
        n.bytes(sta::STA_FLAGS, &flags).bytes(sta::SIGNAL, &[0xC4]);
    });
    let mut scan = Builder::new(FAMILY, 2, 8, cmd::NEW_SCAN_RESULTS, 1);
    scan.u32(attr::IFINDEX, 3);
    scan.nest(attr::BSS, |n| {
        n.bytes(bss::BSSID, &AP.0)
            .bytes(bss::INFORMATION_ELEMENTS, &ies(b"HomeNet", &[2], 0))
            .u32(bss::STATUS, 1);
    });
    vec![
        (
            "deauth_reason7.bin",
            event(cmd::DEAUTHENTICATE)
                .bytes(attr::FRAME, &deauth7)
                .finish(),
        ),
        (
            "deauth_own.bin",
            event(cmd::DEAUTHENTICATE).bytes(attr::FRAME, &own).finish(),
        ),
        (
            "disassoc_reason8.bin",
            event(cmd::DISASSOCIATE)
                .bytes(attr::FRAME, &disassoc8)
                .finish(),
        ),
        (
            "unprot_deauth.bin",
            event(cmd::UNPROT_DEAUTHENTICATE)
                .bytes(attr::FRAME, &deauth7)
                .finish(),
        ),
        (
            "disconnect_by_ap_reason2.bin",
            event(cmd::DISCONNECT)
                .u16(attr::REASON_CODE, 2)
                .flag(attr::DISCONNECTED_BY_AP)
                .finish(),
        ),
        (
            "disconnect_local_reason3.bin",
            event(cmd::DISCONNECT).u16(attr::REASON_CODE, 3).finish(),
        ),
        (
            "connect_wpa3_pmf.bin",
            event(cmd::CONNECT)
                .bytes(attr::MAC, &AP.0)
                .u16(attr::STATUS_CODE, 0)
                .bytes(attr::REQ_IE, &ies(b"HomeNet", &[8], 0x00C0))
                .finish(),
        ),
        (
            "roam.bin",
            event(cmd::ROAM)
                .bytes(attr::MAC, &fake::AP2.0)
                .bytes(attr::REQ_IE, &ies(b"HomeNet", &[2], 0x0080))
                .finish(),
        ),
        ("station_mfp.bin", station.finish()),
        ("scan_bss_rsn.bin", scan.finish()),
    ]
}

/// The `GETFAMILY` reply for nl80211: family id and the `config`, `scan` and `mlme` groups.
pub(crate) fn family_reply() -> Vec<u8> {
    let mut b = Builder::new(0x10, 0, 1, 1, 2);
    b.str(2, "nl80211").u16(1, FAMILY);
    b.nest(7, |groups| {
        for (n, (name, id)) in [("config", 4_u32), ("scan", 5), ("mlme", 7)]
            .into_iter()
            .enumerate()
        {
            let index = u16::try_from(n + 1).expect("few groups");
            groups.nest(index, |g| {
                g.str(1, name).u32(2, id);
            });
        }
    });
    b.finish()
}

/// Where the checked-in fixtures live.
pub(crate) fn dir() -> PathBuf {
    PathBuf::from(env!("CARGO_MANIFEST_DIR"))
        .join("tests")
        .join("fixtures")
}

/// A checked-in fixture.
pub(crate) fn read(name: &str) -> Vec<u8> {
    std::fs::read(dir().join(name)).unwrap_or_else(|e| panic!("fixture {name}: {e}"))
}

#[test]
fn the_checked_in_fixtures_are_the_synthesized_bytes() {
    let mut all = nl80211_fixtures();
    all.push(("nl_family_nl80211.bin", family_reply()));
    for (name, bytes) in all {
        assert_eq!(read(name), bytes, "{name} differs from its builder");
    }
}

/// Write the fixtures again (run with `--ignored` after changing a builder).
#[test]
#[ignore = "writes tests/fixtures"]
fn write_fixtures() {
    let mut all = nl80211_fixtures();
    all.push(("nl_family_nl80211.bin", family_reply()));
    std::fs::create_dir_all(dir()).expect("fixture dir");
    for (name, bytes) in all {
        std::fs::write(dir().join(name), bytes).expect("fixture written");
    }
}
