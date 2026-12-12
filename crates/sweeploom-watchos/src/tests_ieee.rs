//! 802.11 parsing: frame offsets, the protected bit, short bodies, RSN, radiotap.

use super::super::tests_fixtures::{AP, OWN, frame, ie, ies, radiotap, rsn_body};
use super::*;

#[test]
fn deauth_and_disassoc_frames_give_addresses_and_the_reason() {
    let deauth = mgmt(&frame(0xC0, false, OWN, AP, AP, 7)).expect("a deauth");
    assert_eq!(deauth.frame, Frame::Deauth);
    assert_eq!((deauth.da, deauth.sa, deauth.bssid), (OWN, AP, AP));
    assert_eq!((deauth.reason, deauth.protected), (Some(7), false));
    let disassoc = mgmt(&frame(0xA0, false, OWN, AP, AP, 8)).expect("a disassoc");
    assert_eq!(
        (disassoc.frame, disassoc.reason),
        (Frame::Disassoc, Some(8))
    );
}

#[test]
fn a_protected_frame_reads_its_reason_after_the_crypto_header() {
    let bytes = frame(0xC0, true, OWN, AP, AP, 6);
    assert_eq!(bytes.len(), 24 + 8 + 2);
    let parsed = mgmt(&bytes).expect("a protected deauth");
    assert!(parsed.protected);
    assert_eq!(parsed.reason, Some(6));
}

#[test]
fn short_bodies_and_other_frames() {
    let full = frame(0xC0, false, OWN, AP, AP, 7);
    let headless = mgmt(&full[..24]).expect("the header alone is a frame");
    assert_eq!(headless.reason, None);
    assert_eq!(mgmt(&full[..23]), None, "shorter than the header");
    let mut beacon = full.clone();
    beacon[0] = 0x80;
    assert_eq!(mgmt(&beacon), None);
    let mut data = full;
    data[0] = 0x08;
    assert_eq!(mgmt(&data), None);
}

#[test]
fn rsn_gives_security_and_frame_protection() {
    let wpa2 = ies(b"HomeNet", &[2], 0);
    assert_eq!(rsn(&wpa2), (Security::Wpa2Personal, Pmf::Off));
    let wpa3 = ies(b"HomeNet", &[8], 0x00C0);
    assert_eq!(rsn(&wpa3), (Security::Wpa3Personal, Pmf::Required));
    let transition = ies(b"HomeNet", &[2, 8], 0x0080);
    assert_eq!(rsn(&transition), (Security::Wpa3Transition, Pmf::Capable));
    let enterprise = ies(b"Corp", &[1], 0x0080);
    assert_eq!(rsn(&enterprise), (Security::Wpa2Enterprise, Pmf::Capable));
    let owe = ies(b"Cafe", &[18], 0x00C0);
    assert_eq!(rsn(&owe), (Security::Owe, Pmf::Required));
    let open = ie(0, b"CafeGuest");
    assert_eq!(rsn(&open), (Security::Open, Pmf::Off));
    let mut wpa = ie(0, b"Old");
    wpa.extend(ie(221, &[0x00, 0x50, 0xF2, 0x01, 1, 0]));
    assert_eq!(rsn(&wpa), (Security::WpaTkip, Pmf::Off));
    let broken = ie(48, &rsn_body(&[2], 0)[..9]);
    assert_eq!(rsn(&broken), (Security::Unknown, Pmf::Unknown));
    let no_caps = ie(48, &rsn_body(&[2], 0)[..18]);
    assert_eq!(rsn(&no_caps), (Security::Wpa2Personal, Pmf::Off));
}

#[test]
fn elements_stop_at_truncation_and_the_ssid_is_found() {
    let mut buf = ies(b"HomeNet", &[2], 0);
    assert_eq!(ssid(&buf), Some(Ssid(b"HomeNet".to_vec())));
    buf.extend_from_slice(&[0xDD, 40, 1, 2]);
    assert_eq!(
        elements(&buf).len(),
        2,
        "the truncated vendor element is dropped"
    );
    assert_eq!(ssid(&[]), None);
}

#[test]
fn radiotap_length_is_read_little_endian() {
    let captured = radiotap(&frame(0xC0, false, OWN, AP, AP, 7));
    assert_eq!(radiotap_len(&captured), Some(12));
    let frame_at = radiotap_len(&captured).unwrap_or(0);
    assert!(mgmt(&captured[frame_at..]).is_some());
    assert_eq!(
        radiotap_len(&[1, 0, 12, 0, 0, 0, 0, 0]),
        None,
        "version 0 only"
    );
    assert_eq!(
        radiotap_len(&[0, 0, 64, 0, 0, 0, 0, 0]),
        None,
        "longer than the buffer"
    );
    assert_eq!(radiotap_len(&[0, 0]), None);
}
