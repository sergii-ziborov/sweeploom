//! Networks: joins, downgrades, new access points, the PMF note and the caps.

use super::*;

const AP: Mac = Mac([0x02, 0, 0, 0, 0, 0x01]);
const GLOBAL: Mac = Mac([0x00, 0x11, 0x22, 0, 0, 0x01]);
const GLOBAL2: Mac = Mac([0x00, 0x11, 0x22, 0, 0, 0x02]);
const TWIN: Mac = Mac([0x06, 0, 0, 0, 0, 0x77]);

#[test]
fn a_weaker_security_and_a_lost_pmf_are_reported() {
    let mut nets = Nets::default();
    let first = nets.join(
        b"HomeNet",
        Some(AP),
        Security::Wpa3Personal,
        Pmf::Required,
        1,
    );
    assert_eq!(
        first,
        Join {
            joins: 1,
            ..Join::default()
        }
    );
    let down = nets.join(b"HomeNet", Some(AP), Security::Wpa2Personal, Pmf::Off, 2);
    assert_eq!(
        down.weaker,
        Some((Security::Wpa3Personal, Security::Wpa2Personal))
    );
    assert!(down.pmf_lost && down.note_pmf);
    let open = nets.join(b"HomeNet", Some(AP), Security::Open, Pmf::Unknown, 3);
    assert_eq!(open.weaker, Some((Security::Wpa2Personal, Security::Open)));
    let unknown = nets.join(b"HomeNet", None, Security::Unknown, Pmf::Unknown, 4);
    assert_eq!(
        unknown.weaker, None,
        "an unknown security is never a downgrade"
    );
}

#[test]
fn a_new_access_point_counts_after_three_joins_and_a_local_twin_is_marked() {
    let mut nets = Nets::default();
    for n in 0..3 {
        let join = nets.join(
            b"HomeNet",
            Some(GLOBAL),
            Security::Wpa2Personal,
            Pmf::Capable,
            n,
        );
        assert!(!join.new_bssid);
    }
    let second = nets.join(
        b"HomeNet",
        Some(GLOBAL2),
        Security::Wpa2Personal,
        Pmf::Capable,
        4,
    );
    assert!(second.new_bssid && !second.local_twin);
    let twin = nets.join(
        b"HomeNet",
        Some(TWIN),
        Security::Wpa2Personal,
        Pmf::Capable,
        5,
    );
    assert!(twin.new_bssid && twin.local_twin);
    let again = nets.join(
        b"HomeNet",
        Some(TWIN),
        Security::Wpa2Personal,
        Pmf::Capable,
        6,
    );
    assert!(!again.new_bssid, "known now");
    let fresh = nets.join(b"CafeGuest", Some(TWIN), Security::Open, Pmf::Off, 7);
    assert!(
        !fresh.new_bssid,
        "a network with no history has nothing to compare"
    );
}

#[test]
fn the_pmf_note_is_raised_once_per_network() {
    let mut nets = Nets::default();
    assert!(
        nets.join(b"CafeGuest", None, Security::Open, Pmf::Off, 1)
            .note_pmf
    );
    nets.noted(b"CafeGuest");
    assert!(
        !nets
            .join(b"CafeGuest", None, Security::Open, Pmf::Off, 2)
            .note_pmf
    );
    assert_eq!(nets.known(b"CafeGuest"), Some((Security::Open, Pmf::Off)));
}

#[test]
fn caps_keep_the_newest_networks_and_access_points_and_no_raw_address() {
    let mut nets = Nets::default();
    for n in 0..(MAX_NETS as u64 + 5) {
        nets.join(
            format!("net{n}").as_bytes(),
            Some(AP),
            Security::Wpa2Personal,
            Pmf::Off,
            n,
        );
    }
    nets.cap();
    assert_eq!(nets.nets.len(), MAX_NETS);
    assert!(
        !nets.nets.values().any(|n| n.label == "net0"),
        "the oldest went"
    );
    for n in 0..(MAX_BSSIDS as u8 + 3) {
        nets.join(
            b"Busy",
            Some(Mac([0, 1, 2, 3, 4, n])),
            Security::Wpa2Personal,
            Pmf::Off,
            999,
        );
    }
    let busy = nets.nets.get(&net_key(b"Busy")).expect("kept");
    assert_eq!(busy.bssids.len(), MAX_BSSIDS);
    let text = serde_json::to_string(&nets).expect("serializes");
    assert!(
        !text.contains("02:00:00") && !text.contains("00:01:02"),
        "{text}"
    );
    assert_eq!(busy.bssids[0].len(), 16, "salted 64-bit hashes");
}
