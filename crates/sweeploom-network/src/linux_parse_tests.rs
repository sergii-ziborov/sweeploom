use super::*;

/// The kernel's `%08X` of a native-endian word holding these bytes.
fn hex_word(bytes: [u8; 4]) -> String {
    format!("{:08X}", u32::from_ne_bytes(bytes))
}

#[test]
fn v4_hex_decodes_to_the_address() {
    let field = format!("{}:1F90", hex_word([127, 0, 0, 1]));
    assert_eq!(parse_addr(&field), Some("127.0.0.1:8080".parse().unwrap()));
    if cfg!(target_endian = "little") {
        assert_eq!(field, "0100007F:1F90");
    }
}

#[test]
fn v6_four_words_decode_to_the_address() {
    let ip: Ipv6Addr = "2001:db8::1".parse().unwrap();
    let o = ip.octets();
    let field: String = o
        .as_chunks::<4>()
        .0
        .iter()
        .map(|chunk| hex_word([chunk[0], chunk[1], chunk[2], chunk[3]]))
        .collect::<String>()
        + ":01BB";
    assert_eq!(
        parse_addr(&field),
        Some(SocketAddr::new(IpAddr::V6(ip), 443))
    );
    if cfg!(target_endian = "little") {
        let loopback = "00000000000000000000000001000000:0050";
        assert_eq!(parse_addr(loopback), Some("[::1]:80".parse().unwrap()));
    }
    assert_eq!(parse_addr("0100007F"), None);
    assert_eq!(parse_addr("01007F:0050"), None);
    assert_eq!(parse_addr("ZZ00007F:0050"), None);
}

#[test]
fn state_hex_map() {
    assert_eq!(tcp_state("01"), NetState::Established);
    assert_eq!(tcp_state("06"), NetState::TimeWait);
    assert_eq!(tcp_state("0A"), NetState::Listen);
    assert_eq!(tcp_state("0a"), NetState::Listen);
    assert_eq!(tcp_state("0B"), NetState::Closing);
    assert_eq!(tcp_state("08"), NetState::CloseWait);
    assert_eq!(tcp_state("FF"), NetState::Unknown);
}

fn line(local: &str, remote: &str, state: &str, inode: u64) -> String {
    format!(
        "   0: {local} {remote} {state} 00000000:00000000 00:00000000 00000000  1000        0 {inode} 1 0000000000000000 100 0 0 10 0"
    )
}

#[test]
fn tcp_lines_keep_state_and_listening_has_no_remote() {
    let any = format!("{}:0000", hex_word([0, 0, 0, 0]));
    let local = format!("{}:1F90", hex_word([127, 0, 0, 1]));
    let text = format!(
        "  sl  local_address rem_address   st ...\n{}\n{}\n",
        line(&local, &any, "0A", 111),
        line(
            &format!("{}:C350", hex_word([10, 0, 0, 2])),
            &format!("{}:01BB", hex_word([140, 82, 112, 3])),
            "01",
            222
        )
    );
    let rows = parse_table(&text, NetProto::Tcp);
    assert_eq!(rows.len(), 2);
    assert_eq!(rows[0].0, 111);
    assert!(rows[0].1.listening);
    assert_eq!(rows[0].1.remote_addr, None);
    assert_eq!(rows[1].1.state, NetState::Established);
    assert_eq!(rows[1].1.remote.as_deref(), Some("140.82.112.3:443"));
}

#[test]
fn udp_with_a_connected_remote_keeps_it() {
    let local = format!("{}:D431", hex_word([10, 0, 0, 2]));
    let remote = format!("{}:01BB", hex_word([142, 250, 1, 1]));
    let unbound = format!("{}:0000", hex_word([0, 0, 0, 0]));
    let quic = parse_line(&line(&local, &remote, "01", 5), NetProto::Udp).unwrap();
    assert_eq!(quic.1.proto, NetProto::Udp);
    assert_eq!(quic.1.state, NetState::Bound);
    assert_eq!(quic.1.remote_addr, Some("142.250.1.1:443".parse().unwrap()));
    assert!(!quic.1.listening);
    let bound = parse_line(&line(&local, &unbound, "07", 6), NetProto::Udp).unwrap();
    assert_eq!(bound.1.remote_addr, None);
    assert!(bound.1.listening);
}

#[test]
fn socket_inode_reads_the_link_target() {
    assert_eq!(socket_inode("socket:[12345]"), Some(12345));
    assert_eq!(socket_inode("pipe:[1]"), None);
    assert_eq!(socket_inode("/dev/null"), None);
}
