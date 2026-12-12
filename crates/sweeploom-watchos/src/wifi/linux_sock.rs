//! Linux: the generic netlink socket and the read-only nl80211 snapshot (interfaces, station,
//! cached scan results). Used by [`super::linux`].

use std::io;
use std::os::fd::{AsRawFd, FromRawFd, OwnedFd, RawFd};

use super::nl::{self, NLMSG_DONE, NLMSG_ERROR};
use super::nl80211::{self, Iface, Request};
use super::{Event, Pmf, ieee};
pub(super) const SOL_NETLINK: libc::c_int = 270;
pub(super) const NETLINK_ADD_MEMBERSHIP: libc::c_int = 1;
pub(super) const BUF: usize = 64 * 1024;

pub(super) fn check(ret: libc::c_int) -> io::Result<()> {
    if ret == 0 {
        Ok(())
    } else {
        Err(io::Error::last_os_error())
    }
}

/// A generic netlink socket.
pub(super) struct Sock(OwnedFd);

impl Sock {
    pub(super) fn open() -> io::Result<Self> {
        // SAFETY: plain socket(2) call; the result is checked before use.
        let fd = unsafe {
            libc::socket(
                libc::AF_NETLINK,
                libc::SOCK_RAW | libc::SOCK_CLOEXEC,
                libc::NETLINK_GENERIC,
            )
        };
        if fd < 0 {
            return Err(io::Error::last_os_error());
        }
        // SAFETY: `fd` is a fresh descriptor that nothing else owns.
        let owned = unsafe { OwnedFd::from_raw_fd(fd) };
        // SAFETY: sockaddr_nl is plain old data; all-zero (pid and groups 0) is valid.
        let mut addr: libc::sockaddr_nl = unsafe { std::mem::zeroed() };
        addr.nl_family = libc::AF_NETLINK as libc::sa_family_t;
        // SAFETY: `addr` is a valid sockaddr_nl and its size is passed.
        check(unsafe {
            libc::bind(
                fd,
                (&raw const addr).cast(),
                size_of::<libc::sockaddr_nl>() as libc::socklen_t,
            )
        })?;
        Ok(Self(owned))
    }

    pub(super) fn fd(&self) -> RawFd {
        self.0.as_raw_fd()
    }

    pub(super) fn option<T>(
        &self,
        level: libc::c_int,
        name: libc::c_int,
        value: &T,
    ) -> io::Result<()> {
        // SAFETY: `value` is a live `T` and its size is passed; the kernel copies it.
        check(unsafe {
            libc::setsockopt(
                self.fd(),
                level,
                name,
                (value as *const T).cast(),
                size_of::<T>() as libc::socklen_t,
            )
        })
    }

    fn send(&self, bytes: &[u8]) -> io::Result<()> {
        // SAFETY: `bytes` is valid for its length.
        let sent = unsafe { libc::send(self.fd(), bytes.as_ptr().cast(), bytes.len(), 0) };
        if sent < 0 {
            Err(io::Error::last_os_error())
        } else {
            Ok(())
        }
    }

    pub(super) fn recv(&self, buf: &mut [u8]) -> io::Result<usize> {
        // SAFETY: `buf` is writable for its length.
        let got = unsafe { libc::recv(self.fd(), buf.as_mut_ptr().cast(), buf.len(), 0) };
        usize::try_from(got).map_err(|_| io::Error::last_os_error())
    }

    /// Send a request and collect the payloads of its replies, until `DONE` or the ack.
    pub(super) fn ask(&self, req: Request, family: u16, seq: u32) -> io::Result<Vec<Vec<u8>>> {
        self.send(&req.encode(family, seq))?;
        let (mut out, mut buf) = (Vec::new(), vec![0u8; BUF]);
        loop {
            let got = self.recv(&mut buf)?;
            if got == 0 {
                return Ok(out);
            }
            for msg in nl::messages(&buf[..got])
                .into_iter()
                .filter(|m| m.seq == seq)
            {
                match msg.kind {
                    NLMSG_DONE => return Ok(out),
                    NLMSG_ERROR => match nl::error_code(msg.payload).unwrap_or(0) {
                        0 => return Ok(out),
                        code => return Err(io::Error::from_raw_os_error(-code)),
                    },
                    _ => out.push(msg.payload.to_vec()),
                }
            }
        }
    }
}

pub(super) fn first<T>(
    replies: &[Vec<u8>],
    pick: impl Fn(&nl::Genl<'_>) -> Option<T>,
) -> Option<T> {
    replies
        .iter()
        .find_map(|p| nl::genl(p).and_then(|g| pick(&g)))
}

/// Quality 0-100 from dBm (-100 is 0, -50 is 100).
fn quality(dbm: i8) -> u8 {
    u8::try_from((2 * (i32::from(dbm) + 100)).clamp(0, 100)).unwrap_or(0)
}

/// The interfaces and the state of each: our address, the access point, security and PMF.
pub(super) fn snapshot(
    req: &Sock,
    family: u16,
    seq: &mut u32,
) -> io::Result<(Vec<Iface>, Vec<Event>)> {
    *seq += 1;
    let replies = req.ask(Request::Interfaces, family, *seq)?;
    let ifaces: Vec<Iface> = replies
        .iter()
        .filter_map(|p| nl::genl(p).and_then(|g| nl80211::iface(&g)))
        .collect();
    let mut events = Vec::new();
    for iface in ifaces.iter().filter(|i| !i.monitor) {
        let name = iface.name.clone();
        if let Some(mac) = iface.mac {
            events.push(Event::Own {
                iface: name.clone(),
                mac,
            });
        }
        *seq += 1;
        let stations = req
            .ask(Request::Station(iface.index), family, *seq)
            .unwrap_or_default();
        let station = first(&stations, nl80211::station);
        *seq += 1;
        let scans = req
            .ask(Request::Scan(iface.index), family, *seq)
            .unwrap_or_default();
        let Some((bssid, ies)) = first(&scans, nl80211::scan_bss) else {
            continue;
        };
        let (security, rsn_pmf) = ieee::rsn(&ies);
        let pmf = match station {
            Some((_, true, _)) if rsn_pmf == Pmf::Required => Pmf::Required,
            Some((_, true, _)) => Pmf::Capable,
            Some((_, false, _)) => Pmf::Off,
            None => rsn_pmf,
        };
        let ssid = ieee::ssid(&ies).or_else(|| iface.ssid.clone());
        events.push(Event::Connected {
            iface: name.clone(),
            ssid,
            bssid: Some(bssid),
            security,
            pmf,
        });
        if let Some(dbm) = station.and_then(|s| s.2) {
            events.push(Event::Signal {
                iface: name,
                quality: quality(dbm),
            });
        }
    }
    Ok((ifaces, events))
}

pub(super) fn pipe() -> io::Result<(OwnedFd, OwnedFd)> {
    let mut fds = [0; 2];
    // SAFETY: `fds` has room for the two descriptors pipe2 writes.
    check(unsafe { libc::pipe2(fds.as_mut_ptr(), libc::O_CLOEXEC) })?;
    // SAFETY: both descriptors are fresh and owned by nobody else.
    Ok(unsafe { (OwnedFd::from_raw_fd(fds[0]), OwnedFd::from_raw_fd(fds[1])) })
}
