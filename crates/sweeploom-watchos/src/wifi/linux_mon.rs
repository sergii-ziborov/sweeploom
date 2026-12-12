//! The optional monitor path (Linux): frames from an interface that is **already** in monitor mode.
//! SweepLoom never switches modes. A classic BPF filter lets only deauthentication and
//! disassociation frames wake the listener. The filter and the frame check are cfg-free (tested on
//! every OS with a small interpreter); the socket needs `CAP_NET_RAW`.

use super::{Event, Mac, ieee};

/// One classic BPF instruction (`struct sock_filter`).
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
#[repr(C)]
pub(crate) struct Insn {
    /// Opcode.
    pub code: u16,
    /// Jump if true.
    pub jt: u8,
    /// Jump if false.
    pub jf: u8,
    /// Constant.
    pub k: u32,
}

const fn op(code: u16, jt: u8, jf: u8, k: u32) -> Insn {
    Insn { code, jt, jf, k }
}

/// `BPF_LD|BPF_B|BPF_ABS`, `BPF_LD|BPF_B|BPF_IND`, `BPF_ALU|BPF_LSH|BPF_K`, `BPF_ALU|BPF_OR|BPF_X`,
/// `BPF_ALU|BPF_AND|BPF_K`, `BPF_MISC|BPF_TAX`, `BPF_JMP|BPF_JEQ|BPF_K`, `BPF_RET|BPF_K`.
pub(crate) mod code {
    pub(crate) const LDB_ABS: u16 = 0x30;
    pub(crate) const LDB_IND: u16 = 0x50;
    pub(crate) const LSH_K: u16 = 0x64;
    pub(crate) const OR_X: u16 = 0x4c;
    pub(crate) const AND_K: u16 = 0x54;
    pub(crate) const TAX: u16 = 0x07;
    pub(crate) const JEQ_K: u16 = 0x15;
    pub(crate) const RET_K: u16 = 0x06;
}

/// `X = radiotap it_len; A = frame control byte 0 & 0xfc; accept 0xc0 and 0xa0 (256 bytes)`.
pub(crate) const FILTER: [Insn; 12] = [
    op(code::LDB_ABS, 0, 0, 3),
    op(code::LSH_K, 0, 0, 8),
    op(code::TAX, 0, 0, 0),
    op(code::LDB_ABS, 0, 0, 2),
    op(code::OR_X, 0, 0, 0),
    op(code::TAX, 0, 0, 0),
    op(code::LDB_IND, 0, 0, 0),
    op(code::AND_K, 0, 0, 0xfc),
    op(code::JEQ_K, 2, 0, ieee::FC_DEAUTH as u32),
    op(code::JEQ_K, 1, 0, ieee::FC_DISASSOC as u32),
    op(code::RET_K, 0, 0, 0),
    op(code::RET_K, 0, 0, 256),
];

const BROADCAST: Mac = Mac([0xff; 6]);

/// A captured packet as an event, when it is a deauth or disassoc frame about us: the access
/// point we are on, or addressed to us or to everyone.
pub(crate) fn event(
    packet: &[u8],
    iface: &str,
    ap: Option<Mac>,
    own: Option<Mac>,
) -> Option<Event> {
    let frame = ieee::mgmt(&packet[ieee::radiotap_len(packet)?..])?;
    let ours = Some(frame.bssid) == ap || Some(frame.da) == own || frame.da == BROADCAST;
    ours.then(|| Event::Mgmt {
        iface: iface.to_owned(),
        frame: frame.frame,
        sa: frame.sa,
        da: frame.da,
        bssid: frame.bssid,
        reason: frame.reason,
        protected: frame.protected,
        unprotected_dropped: false,
        monitor: true,
    })
}

/// A raw packet socket bound to `ifindex` with [`FILTER`] attached. `EPERM` without `CAP_NET_RAW`.
#[cfg(target_os = "linux")]
pub(crate) fn open(ifindex: u32) -> std::io::Result<std::os::fd::OwnedFd> {
    use std::io;
    use std::os::fd::{FromRawFd, OwnedFd};
    let proto = (libc::ETH_P_ALL as u16).to_be();
    // SAFETY: plain socket(2) call; the result is checked before use.
    let fd = unsafe {
        libc::socket(
            libc::AF_PACKET,
            libc::SOCK_RAW | libc::SOCK_CLOEXEC,
            i32::from(proto),
        )
    };
    if fd < 0 {
        return Err(io::Error::last_os_error());
    }
    // SAFETY: `fd` is a fresh descriptor that nothing else owns.
    let owned = unsafe { OwnedFd::from_raw_fd(fd) };
    let program = libc::sock_fprog {
        len: FILTER.len() as u16,
        filter: FILTER.as_ptr().cast_mut().cast(),
    };
    // SAFETY: `program` points at FILTER, whose layout is `struct sock_filter`; the kernel copies
    // it during the call.
    let ok = unsafe {
        libc::setsockopt(
            fd,
            libc::SOL_SOCKET,
            libc::SO_ATTACH_FILTER,
            (&raw const program).cast(),
            size_of::<libc::sock_fprog>() as libc::socklen_t,
        )
    };
    if ok != 0 {
        return Err(io::Error::last_os_error());
    }
    // SAFETY: sockaddr_ll is plain old data; all-zero is valid before the fields are set.
    let mut addr: libc::sockaddr_ll = unsafe { std::mem::zeroed() };
    addr.sll_family = libc::AF_PACKET as u16;
    addr.sll_protocol = proto;
    addr.sll_ifindex = ifindex as i32;
    // SAFETY: `addr` is a valid sockaddr_ll and its size is passed.
    let ok = unsafe {
        libc::bind(
            fd,
            (&raw const addr).cast(),
            size_of::<libc::sockaddr_ll>() as libc::socklen_t,
        )
    };
    if ok != 0 {
        return Err(io::Error::last_os_error());
    }
    Ok(owned)
}

#[cfg(test)]
mod tests {
    use super::super::tests_fixtures::{AP, OWN, frame, radiotap};
    use super::*;

    /// Just enough classic BPF to run [`FILTER`].
    fn run(program: &[Insn], packet: &[u8]) -> u32 {
        let (mut a, mut x, mut pc) = (0u32, 0u32, 0usize);
        let byte = |at: u32| packet.get(at as usize).map(|b| u32::from(*b));
        while let Some(insn) = program.get(pc) {
            pc += 1;
            match insn.code {
                code::LDB_ABS => match byte(insn.k) {
                    Some(b) => a = b,
                    None => return 0,
                },
                code::LDB_IND => match byte(x + insn.k) {
                    Some(b) => a = b,
                    None => return 0,
                },
                code::LSH_K => a <<= insn.k,
                code::OR_X => a |= x,
                code::AND_K => a &= insn.k,
                code::TAX => x = a,
                code::JEQ_K => pc += usize::from(if a == insn.k { insn.jt } else { insn.jf }),
                code::RET_K => return insn.k,
                other => panic!("opcode {other:#x} is not in the filter"),
            }
        }
        0
    }

    #[test]
    fn the_filter_keeps_deauth_and_disassoc_frames_only() {
        let deauth = radiotap(&frame(0xC0, false, OWN, AP, AP, 7));
        assert_eq!(run(&FILTER, &deauth), 256);
        let disassoc = radiotap(&frame(0xA0, false, OWN, AP, AP, 8));
        assert_eq!(run(&FILTER, &disassoc), 256);
        let mut data = deauth.clone();
        data[12] = 0x08;
        assert_eq!(run(&FILTER, &data), 0, "a data frame");
        let mut version = deauth.clone();
        version[12] = 0xC1;
        assert_eq!(
            run(&FILTER, &version),
            256,
            "the protocol version bits are masked"
        );
        assert_eq!(run(&FILTER, &deauth[..5]), 0, "too short");
    }

    #[test]
    fn only_frames_about_us_become_events() {
        let deauth = radiotap(&frame(0xC0, false, OWN, AP, AP, 7));
        let event = event(&deauth, "mon0", Some(AP), Some(OWN));
        assert!(matches!(
            event,
            Some(Event::Mgmt {
                monitor: true,
                reason: Some(7),
                ..
            })
        ));
        let other = Mac([0x02, 9, 9, 9, 9, 9]);
        let elsewhere = radiotap(&frame(0xC0, false, other, other, other, 7));
        assert_eq!(super::event(&elsewhere, "mon0", Some(AP), Some(OWN)), None);
        let broadcast = radiotap(&frame(0xC0, false, BROADCAST, other, other, 7));
        assert!(super::event(&broadcast, "mon0", Some(AP), Some(OWN)).is_some());
        assert_eq!(super::event(&[1, 2, 3], "mon0", None, None), None);
    }
}
