//! Unix reverse DNS via `getnameinfo` (macOS and Linux).

use std::mem::size_of;
use std::net::IpAddr;
use std::ptr;

/// A socket address in the exact layout `getnameinfo` reads.
pub(crate) enum SockAddr {
    V4(libc::sockaddr_in),
    V6(libc::sockaddr_in6),
}

impl SockAddr {
    pub(crate) fn of(ip: IpAddr) -> Self {
        match ip {
            IpAddr::V4(addr) => {
                // SAFETY: `sockaddr_in` is plain old data; all-zero is a valid value.
                let mut sa: libc::sockaddr_in = unsafe { std::mem::zeroed() };
                #[cfg(target_os = "macos")]
                {
                    sa.sin_len = size_of::<libc::sockaddr_in>() as u8;
                }
                sa.sin_family = libc::AF_INET as libc::sa_family_t;
                // `s_addr` is stored in network order: its memory bytes are the octets.
                sa.sin_addr.s_addr = u32::from_ne_bytes(addr.octets());
                Self::V4(sa)
            }
            IpAddr::V6(addr) => {
                // SAFETY: `sockaddr_in6` is plain old data; all-zero is a valid value.
                let mut sa: libc::sockaddr_in6 = unsafe { std::mem::zeroed() };
                #[cfg(target_os = "macos")]
                {
                    sa.sin6_len = size_of::<libc::sockaddr_in6>() as u8;
                }
                sa.sin6_family = libc::AF_INET6 as libc::sa_family_t;
                sa.sin6_addr.s6_addr = addr.octets();
                Self::V6(sa)
            }
        }
    }

    fn raw(&self) -> (*const libc::sockaddr, libc::socklen_t) {
        match self {
            Self::V4(sa) => (
                ptr::from_ref(sa).cast(),
                size_of::<libc::sockaddr_in>() as libc::socklen_t,
            ),
            Self::V6(sa) => (
                ptr::from_ref(sa).cast(),
                size_of::<libc::sockaddr_in6>() as libc::socklen_t,
            ),
        }
    }
}

/// PTR name of `ip`, or `None` when the resolver has no name for it.
pub(crate) fn lookup(ip: IpAddr) -> Option<String> {
    let addr = SockAddr::of(ip);
    let (sa, len) = addr.raw();
    let mut host = [0 as libc::c_char; 1025];
    // SAFETY: `sa`/`len` describe `addr`, which outlives the call; `host` is a
    // writable buffer of exactly `host.len()` bytes; no service buffer.
    let rc = unsafe {
        libc::getnameinfo(
            sa,
            len,
            host.as_mut_ptr(),
            host.len() as libc::socklen_t,
            ptr::null_mut(),
            0,
            libc::NI_NAMEREQD,
        )
    };
    if rc != 0 {
        return None;
    }
    let bytes: Vec<u8> = host
        .iter()
        .take_while(|byte| **byte != 0)
        .map(|byte| *byte as u8)
        .collect();
    String::from_utf8(bytes).ok()
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn sockaddr_builder_sets_family_and_address() {
        let SockAddr::V4(v4) = SockAddr::of("140.82.112.3".parse().unwrap()) else {
            panic!("v4");
        };
        assert_eq!(i32::from(v4.sin_family), libc::AF_INET);
        assert_eq!(v4.sin_addr.s_addr.to_ne_bytes(), [140, 82, 112, 3]);
        let ip: std::net::Ipv6Addr = "2001:db8::1".parse().unwrap();
        let SockAddr::V6(v6) = SockAddr::of(IpAddr::V6(ip)) else {
            panic!("v6");
        };
        assert_eq!(i32::from(v6.sin6_family), libc::AF_INET6);
        assert_eq!(v6.sin6_addr.s6_addr, ip.octets());
        assert_eq!(SockAddr::of(IpAddr::V6(ip)).raw().1, 28);
        assert_eq!(SockAddr::of("1.2.3.4".parse().unwrap()).raw().1, 16);
    }
}
