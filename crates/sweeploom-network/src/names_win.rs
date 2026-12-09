//! Windows reverse DNS: `WSAStartup` once per worker, then `GetNameInfoW`.

use std::mem::size_of;
use std::net::IpAddr;
use std::ptr;

use windows_sys::Win32::Networking::WinSock::{
    AF_INET, AF_INET6, GetNameInfoW, IN_ADDR, IN_ADDR_0, IN6_ADDR, IN6_ADDR_0, NI_MAXHOST,
    NI_NAMEREQD, SOCKADDR, SOCKADDR_IN, SOCKADDR_IN6, WSADATA, WSAStartup,
};

/// Version 2.2.
const WINSOCK_2_2: u16 = 0x0202;

/// Start Winsock for this worker. `WSAStartup` is reference-counted, so one
/// call per worker thread is balanced by process exit.
pub(crate) fn init() {
    let mut data = WSADATA::default();
    // SAFETY: `data` is a live, writable WSADATA owned by this frame.
    let _ = unsafe { WSAStartup(WINSOCK_2_2, &mut data) };
}

/// A socket address in the exact layout `GetNameInfoW` reads.
pub(crate) enum SockAddr {
    V4(SOCKADDR_IN),
    V6(SOCKADDR_IN6),
}

impl SockAddr {
    pub(crate) fn of(ip: IpAddr) -> Self {
        match ip {
            IpAddr::V4(addr) => Self::V4(SOCKADDR_IN {
                sin_family: AF_INET,
                sin_port: 0,
                sin_addr: IN_ADDR {
                    // `S_addr` is stored in network order: its memory bytes are the octets.
                    S_un: IN_ADDR_0 {
                        S_addr: u32::from_ne_bytes(addr.octets()),
                    },
                },
                sin_zero: [0; 8],
            }),
            IpAddr::V6(addr) => Self::V6(SOCKADDR_IN6 {
                sin6_family: AF_INET6,
                sin6_addr: IN6_ADDR {
                    u: IN6_ADDR_0 {
                        Byte: addr.octets(),
                    },
                },
                ..SOCKADDR_IN6::default()
            }),
        }
    }

    fn raw(&self) -> (*const SOCKADDR, i32) {
        match self {
            Self::V4(sa) => (ptr::from_ref(sa).cast(), size_of::<SOCKADDR_IN>() as i32),
            Self::V6(sa) => (ptr::from_ref(sa).cast(), size_of::<SOCKADDR_IN6>() as i32),
        }
    }
}

/// PTR name of `ip`, or `None` when the resolver has no name for it.
pub(crate) fn lookup(ip: IpAddr) -> Option<String> {
    let addr = SockAddr::of(ip);
    let (sa, len) = addr.raw();
    let mut host = [0_u16; NI_MAXHOST as usize];
    // SAFETY: `sa`/`len` describe `addr`, which outlives the call; `host` is a
    // writable buffer of exactly `host.len()` WCHARs; no service buffer.
    let rc = unsafe {
        GetNameInfoW(
            sa,
            len,
            host.as_mut_ptr(),
            host.len() as u32,
            ptr::null_mut(),
            0,
            NI_NAMEREQD as i32,
        )
    };
    if rc != 0 {
        return None;
    }
    let end = host
        .iter()
        .position(|unit| *unit == 0)
        .unwrap_or(host.len());
    String::from_utf16(&host[..end]).ok()
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn sockaddr_layouts_hold_the_address() {
        let SockAddr::V4(v4) = SockAddr::of("140.82.112.3".parse().unwrap()) else {
            panic!("v4");
        };
        assert_eq!(v4.sin_family, AF_INET);
        // SAFETY: test reads the field it just wrote.
        let raw = unsafe { v4.sin_addr.S_un.S_addr };
        assert_eq!(raw.to_ne_bytes(), [140, 82, 112, 3]);
        let ip: std::net::Ipv6Addr = "2001:db8::1".parse().unwrap();
        let SockAddr::V6(v6) = SockAddr::of(IpAddr::V6(ip)) else {
            panic!("v6");
        };
        assert_eq!(v6.sin6_family, AF_INET6);
        // SAFETY: test reads the field it just wrote.
        assert_eq!(unsafe { v6.sin6_addr.u.Byte }, ip.octets());
        assert_eq!(SockAddr::of(IpAddr::V6(ip)).raw().1, 28);
        assert_eq!(SockAddr::of("1.2.3.4".parse().unwrap()).raw().1, 16);
    }
}
