//! Netlink and nl80211: encoding, parsing, the constant table and the synthesized fixtures.

use super::super::nl80211::{self, Request, attr, bss, cmd, ctrl, sta};
use super::super::tests_fixtures::{AP, FAMILY, OWN, family_reply, read};
use super::super::{Event, Frame, Mac, Pmf, Security, Ssid};
use super::*;

fn one(bytes: &[u8]) -> Genl<'_> {
    let msgs = messages(bytes);
    assert_eq!(msgs.len(), 1, "one message");
    assert_eq!(msgs[0].kind, FAMILY);
    genl(msgs[0].payload).expect("a generic header")
}

fn fixture_events(name: &str) -> Vec<Event> {
    let bytes = read(name);
    let msg = one(&bytes);
    assert_eq!(nl80211::ifindex(&msg), Some(3));
    nl80211::decode(&msg, "wlan0")
}

#[test]
fn messages_round_trip_with_alignment_and_nesting() {
    let mut b = Builder::new(FAMILY, NLM_F_REQUEST, 9, 5, 1);
    b.str(4, "wlan0").u16(54, 7).flag(71);
    b.nest(21, |n| {
        n.bytes(7, &[0xC4]);
    });
    let bytes = b.finish();
    assert_eq!(bytes.len() % 4, 0);
    assert_eq!(
        u32::from_ne_bytes(bytes[..4].try_into().unwrap_or_default()) as usize,
        bytes.len()
    );
    let msg = messages(&bytes)[0];
    assert_eq!((msg.kind, msg.flags, msg.seq), (FAMILY, NLM_F_REQUEST, 9));
    let g = genl(msg.payload).expect("generic header");
    assert_eq!(g.cmd, 5);
    let list = attrs(g.attrs);
    assert_eq!(
        list.iter().map(|(k, _)| *k).collect::<Vec<_>>(),
        [4, 54, 71, 21],
        "nested flag masked"
    );
    assert_eq!(as_str(list[0].1), "wlan0");
    assert_eq!(as_u16(list[1].1), Some(7));
    assert!(list[2].1.is_empty());
    assert_eq!(attr(list[3].1, 7), Some(&[0xC4][..]));
    assert_eq!(align(5), 8);
}

#[test]
fn truncated_input_stops_cleanly() {
    let bytes = Builder::new(FAMILY, 0, 1, 39, 1).u32(3, 3).finish();
    assert!(
        messages(&bytes[..bytes.len() - 1]).is_empty(),
        "length past the buffer"
    );
    assert!(messages(&bytes[..10]).is_empty(), "shorter than a header");
    let g = genl(&bytes[16..bytes.len() - 2]).expect("header");
    assert!(attrs(g.attrs).is_empty(), "a cut attribute is dropped");
    assert_eq!(genl(&[]), None);
    let mut two = bytes.clone();
    two.extend_from_slice(&bytes);
    assert_eq!(messages(&two).len(), 2);
}

#[test]
fn error_and_done_messages_are_told_apart() {
    let mut err = Builder::new(NLMSG_ERROR, 0, 4, 0, 0).finish();
    err[16..20].copy_from_slice(&(-1_i32).to_ne_bytes());
    let msg = messages(&err)[0];
    assert_eq!((msg.kind, error_code(msg.payload)), (NLMSG_ERROR, Some(-1)));
    let done = Builder::new(NLMSG_DONE, 2, 4, 0, 0).finish();
    assert_eq!(messages(&done)[0].kind, NLMSG_DONE);
    assert_eq!(error_code(&[1]), None);
}

#[test]
fn the_constant_table_matches_the_kernel_headers() {
    // genetlink.h: GENL_ID_CTRL = NLMSG_MIN_TYPE (0x10), CTRL_CMD_GETFAMILY = 3,
    // CTRL_ATTR_FAMILY_ID 1, FAMILY_NAME 2, MCAST_GROUPS 7, MCAST_GRP_NAME 1, MCAST_GRP_ID 2.
    assert_eq!((ctrl::ID, ctrl::CMD_GETFAMILY), (0x10, 3));
    assert_eq!(
        (ctrl::FAMILY_ID, ctrl::FAMILY_NAME, ctrl::MCAST_GROUPS),
        (1, 2, 7)
    );
    assert_eq!((ctrl::GRP_NAME, ctrl::GRP_ID), (1, 2));
    // nl80211.h, enum nl80211_commands.
    let cmds = [
        (cmd::GET_INTERFACE, 5),
        (cmd::NEW_INTERFACE, 7),
        (cmd::GET_STATION, 17),
        (cmd::NEW_STATION, 19),
        (cmd::GET_SCAN, 32),
        (cmd::NEW_SCAN_RESULTS, 34),
        (cmd::DEAUTHENTICATE, 39),
        (cmd::DISASSOCIATE, 40),
        (cmd::CONNECT, 46),
        (cmd::ROAM, 47),
        (cmd::DISCONNECT, 48),
        (cmd::UNPROT_DEAUTHENTICATE, 70),
        (cmd::UNPROT_DISASSOCIATE, 71),
    ];
    assert!(cmds.iter().all(|(a, b)| a == b), "{cmds:?}");
    // enum nl80211_attrs.
    let attrs = [
        (attr::WIPHY, 1),
        (attr::IFINDEX, 3),
        (attr::IFNAME, 4),
        (attr::IFTYPE, 5),
        (attr::MAC, 6),
        (attr::STA_INFO, 21),
        (attr::BSS, 47),
        (attr::FRAME, 51),
        (attr::SSID, 52),
        (attr::REASON_CODE, 54),
        (attr::DISCONNECTED_BY_AP, 71),
        (attr::STATUS_CODE, 72),
        (attr::REQ_IE, 77),
    ];
    assert!(attrs.iter().all(|(a, b)| a == b), "{attrs:?}");
    // enum nl80211_bss, nl80211_bss_status, nl80211_sta_info, nl80211_sta_flags, nl80211_iftype.
    assert_eq!(
        (
            bss::BSSID,
            bss::INFORMATION_ELEMENTS,
            bss::STATUS,
            bss::ASSOCIATED
        ),
        (1, 6, 9, 1)
    );
    assert_eq!((sta::SIGNAL, sta::STA_FLAGS, sta::FLAG_MFP), (7, 17, 4));
    assert_eq!(nl80211::IFTYPE_MONITOR, 6);
}

#[test]
fn the_family_reply_gives_the_id_and_the_mlme_group() {
    let bytes = read("nl_family_nl80211.bin");
    assert_eq!(bytes, family_reply());
    let msg = messages(&bytes)[0];
    assert_eq!(msg.kind, ctrl::ID);
    let g = genl(msg.payload).expect("generic header");
    assert_eq!(nl80211::family(&g), Some((FAMILY, Some(7))));
}

#[test]
fn requests_are_the_four_read_only_dumps() {
    let family = Request::Family.encode(FAMILY, 1);
    let msg = messages(&family)[0];
    assert_eq!((msg.kind, msg.flags), (ctrl::ID, NLM_F_REQUEST | NLM_F_ACK));
    let g = genl(msg.payload).expect("generic header");
    assert_eq!(g.cmd, ctrl::CMD_GETFAMILY);
    assert_eq!(
        attr(g.attrs, ctrl::FAMILY_NAME).map(as_str).as_deref(),
        Some("nl80211")
    );
    for (request, command) in [
        (Request::Interfaces, cmd::GET_INTERFACE),
        (Request::Station(3), cmd::GET_STATION),
        (Request::Scan(3), cmd::GET_SCAN),
    ] {
        let bytes = request.encode(FAMILY, 2);
        let msg = messages(&bytes)[0];
        assert_eq!(msg.flags, NLM_F_REQUEST | NLM_F_DUMP);
        assert_eq!(genl(msg.payload).map(|g| g.cmd), Some(command));
    }
}

fn mgmt_of(event: &Event) -> (Frame, Mac, Option<u16>, bool) {
    match event {
        Event::Mgmt {
            frame,
            sa,
            reason,
            unprotected_dropped,
            ..
        } => (*frame, *sa, *reason, *unprotected_dropped),
        other => panic!("not a frame: {other:?}"),
    }
}

#[test]
fn frame_events_decode_to_mgmt() {
    let deauth = fixture_events("deauth_reason7.bin");
    assert_eq!(mgmt_of(&deauth[0]), (Frame::Deauth, AP, Some(7), false));
    let own = fixture_events("deauth_own.bin");
    assert_eq!(mgmt_of(&own[0]).1, OWN, "sent by us");
    let disassoc = fixture_events("disassoc_reason8.bin");
    assert_eq!(mgmt_of(&disassoc[0]), (Frame::Disassoc, AP, Some(8), false));
    let unprot = fixture_events("unprot_deauth.bin");
    assert_eq!(mgmt_of(&unprot[0]), (Frame::Deauth, AP, Some(7), true));
}

#[test]
fn disconnect_connect_and_roam_decode() {
    let by_ap = fixture_events("disconnect_by_ap_reason2.bin");
    assert!(matches!(
        by_ap[0],
        Event::Disconnected {
            by_ap: Some(true),
            reason: Some(2),
            ..
        }
    ));
    let local = fixture_events("disconnect_local_reason3.bin");
    assert!(matches!(
        local[0],
        Event::Disconnected {
            by_ap: Some(false),
            reason: Some(3),
            ..
        }
    ));
    let connect = fixture_events("connect_wpa3_pmf.bin");
    let Event::Connected {
        ssid,
        bssid,
        security,
        pmf,
        ..
    } = &connect[0]
    else {
        panic!("connected expected: {connect:?}");
    };
    assert_eq!(
        (ssid.clone(), *bssid),
        (Some(Ssid(b"HomeNet".to_vec())), Some(AP))
    );
    assert_eq!((*security, *pmf), (Security::Wpa3Personal, Pmf::Required));
    let roam = fixture_events("roam.bin");
    assert!(matches!(roam[0], Event::Roam { start: false, .. }));
    assert!(matches!(
        roam[1],
        Event::Connected {
            pmf: Pmf::Capable,
            ..
        }
    ));
}

#[test]
fn dump_replies_give_the_station_flags_and_the_associated_bss() {
    let station = read("station_mfp.bin");
    let (mac, mfp, signal) = nl80211::station(&one(&station)).expect("a station");
    assert_eq!((mac, mfp, signal), (AP, true, Some(-60)));
    let scan = read("scan_bss_rsn.bin");
    let (bssid, ies) = nl80211::scan_bss(&one(&scan)).expect("the associated bss");
    assert_eq!(bssid, AP);
    assert_eq!(
        super::super::ieee::rsn(&ies),
        (Security::Wpa2Personal, Pmf::Off)
    );
    let other = Builder::new(FAMILY, 2, 1, cmd::NEW_SCAN_RESULTS, 1)
        .nest(attr::BSS, |n| {
            n.bytes(bss::BSSID, &AP.0).u32(bss::STATUS, 0);
        })
        .finish();
    assert_eq!(
        nl80211::scan_bss(&one(&other)),
        None,
        "only the associated one"
    );
    let iface = Builder::new(FAMILY, 2, 1, cmd::NEW_INTERFACE, 1)
        .u32(attr::IFINDEX, 3)
        .str(attr::IFNAME, "wlan0")
        .bytes(attr::MAC, &OWN.0)
        .u32(attr::IFTYPE, 2)
        .finish();
    let parsed = nl80211::iface(&one(&iface)).expect("an interface");
    assert_eq!(
        (
            parsed.index,
            parsed.name.as_str(),
            parsed.mac,
            parsed.monitor
        ),
        (3, "wlan0", Some(OWN), false)
    );
}
