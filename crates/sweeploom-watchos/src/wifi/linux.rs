//! Linux: nl80211 `mlme` multicast over a hand-written netlink socket. No root and no capability
//! for any of it (`CAP_NET_RAW` only for the optional monitor path). One thread,
//! "sweeploom-wifi", blocks in `poll` with no timeout: zero wakeups while nothing happens.
//! Requests are only the four read-only ones of [`Request`].

use std::collections::HashMap;
use std::io;
use std::os::fd::{AsRawFd, OwnedFd, RawFd};
use std::time::SystemTime;

use super::linux_sock::{BUF, NETLINK_ADD_MEMBERSHIP, SOL_NETLINK, Sock, first, pipe, snapshot};
use super::nl80211::{self, Iface, Request};
use super::{Backend, Event, Handle, Mac, Options, Sink, Stamped, Status, linux_mon, nl};

fn stamp(event: Event) -> Stamped {
    Stamped {
        at: SystemTime::now(),
        event,
    }
}

fn sandbox() -> io::Error {
    io::Error::new(
        io::ErrorKind::Unsupported,
        "No Wi-Fi events visible (sandbox)",
    )
}

/// Everything the listener thread owns.
struct Listener {
    req: Sock,
    events: Sock,
    family: u16,
    seq: u32,
    names: HashMap<u32, String>,
    ap: Option<Mac>,
    own: Option<Mac>,
    mon: Option<(OwnedFd, String)>,
    sink: Sink,
}

impl Listener {
    fn send(&mut self, event: Event) {
        match &event {
            Event::Connected { bssid, .. } => self.ap = *bssid,
            Event::Own { mac, .. } => self.own = Some(*mac),
            _ => {}
        }
        (self.sink)(stamp(event));
    }

    fn read_events(&mut self, buf: &mut [u8]) {
        match self.events.recv(buf) {
            Ok(got) => {
                let mut out = Vec::new();
                for msg in nl::messages(&buf[..got])
                    .into_iter()
                    .filter(|m| m.kind == self.family)
                {
                    let Some(genl) = nl::genl(msg.payload) else {
                        continue;
                    };
                    let index = nl80211::ifindex(&genl).unwrap_or(0);
                    let name = self
                        .names
                        .get(&index)
                        .cloned()
                        .unwrap_or_else(|| format!("wlan#{index}"));
                    out.extend(nl80211::decode(&genl, &name));
                }
                out.into_iter().for_each(|event| self.send(event));
            }
            Err(e) if e.raw_os_error() == Some(libc::ENOBUFS) => {
                self.send(Event::Status(Status::Dropped(1)));
                if let Ok((_, events)) = snapshot(&self.req, self.family, &mut self.seq) {
                    events.into_iter().for_each(|event| self.send(event));
                }
            }
            Err(_) => {}
        }
    }

    fn read_monitor(&mut self, buf: &mut [u8]) {
        let Some((fd, name)) = &self.mon else {
            return;
        };
        // SAFETY: `buf` is writable for its length and `fd` is open.
        let got = unsafe { libc::recv(fd.as_raw_fd(), buf.as_mut_ptr().cast(), buf.len(), 0) };
        let Ok(got) = usize::try_from(got) else {
            return;
        };
        if let Some(event) = linux_mon::event(&buf[..got], name, self.ap, self.own) {
            self.send(event);
        }
    }

    fn run(mut self, stop: &OwnedFd) {
        let mut buf = vec![0u8; BUF];
        let poll = |fd: RawFd| libc::pollfd {
            fd,
            events: libc::POLLIN,
            revents: 0,
        };
        loop {
            let mut fds = vec![poll(self.events.fd()), poll(stop.as_raw_fd())];
            if let Some((fd, _)) = &self.mon {
                fds.push(poll(fd.as_raw_fd()));
            }
            // SAFETY: `fds` is a live array of pollfd and its length is passed; no timeout.
            let ready = unsafe { libc::poll(fds.as_mut_ptr(), fds.len() as libc::nfds_t, -1) };
            if ready < 0 {
                if io::Error::last_os_error().kind() == io::ErrorKind::Interrupted {
                    continue;
                }
                return;
            }
            if fds[1].revents != 0 {
                return;
            }
            if fds[0].revents & libc::POLLIN != 0 {
                self.read_events(&mut buf);
            } else if fds[0].revents != 0 {
                self.send(Event::Status(Status::Failed(
                    "the nl80211 socket closed".to_owned(),
                )));
                return;
            }
            if fds.get(2).is_some_and(|f| f.revents & libc::POLLIN != 0) {
                self.read_monitor(&mut buf);
            }
        }
    }
}

fn monitor(opts: Options, ifaces: &[Iface], sink: &Sink) -> Option<(OwnedFd, String)> {
    let iface = ifaces.iter().find(|i| i.monitor).filter(|_| opts.monitor)?;
    match linux_mon::open(iface.index) {
        Ok(fd) => Some((fd, iface.name.clone())),
        Err(e) if matches!(e.raw_os_error(), Some(libc::EPERM | libc::EACCES)) => {
            sink(stamp(Event::Status(Status::MonitorNeedsCapNetRaw)));
            None
        }
        Err(e) => {
            sink(stamp(Event::Status(Status::Failed(e.to_string()))));
            None
        }
    }
}

/// Start the listener.
pub(super) fn start(opts: Options, sink: Sink) -> io::Result<Handle> {
    let req = Sock::open().map_err(|_| sandbox())?;
    let timeout = libc::timeval {
        tv_sec: 2,
        tv_usec: 0,
    };
    req.option(libc::SOL_SOCKET, libc::SO_RCVTIMEO, &timeout)?;
    let mut seq = 1;
    let replies = req.ask(Request::Family, 0, seq).map_err(|_| sandbox())?;
    let (family, mlme) = first(&replies, nl80211::family).ok_or_else(sandbox)?;
    let events = Sock::open()?;
    events.option(
        SOL_NETLINK,
        NETLINK_ADD_MEMBERSHIP,
        &mlme.ok_or_else(sandbox)?,
    )?;
    let (ifaces, now) = snapshot(&req, family, &mut seq)?;
    if ifaces.iter().all(|i| i.monitor) {
        sink(stamp(Event::Status(Status::NoAdapter)));
    }
    let mon = monitor(opts, &ifaces, &sink);
    let backend = if mon.is_some() {
        Backend::LinuxNl80211Monitor
    } else {
        Backend::LinuxNl80211
    };
    sink(stamp(Event::Status(Status::Listening(backend))));
    let names = ifaces.iter().map(|i| (i.index, i.name.clone())).collect();
    let mut listener = Listener {
        req,
        events,
        family,
        seq,
        names,
        ap: None,
        own: None,
        mon,
        sink,
    };
    now.into_iter().for_each(|event| listener.send(event));
    let (stop_read, stop_write) = pipe()?;
    let thread = std::thread::Builder::new()
        .name("sweeploom-wifi".to_owned())
        .spawn(move || listener.run(&stop_read))?;
    Ok(Handle::new(move || {
        // SAFETY: one byte from a live buffer to the open write end of the stop pipe.
        let _ = unsafe { libc::write(stop_write.as_raw_fd(), [1u8].as_ptr().cast(), 1) };
        let _ = thread.join();
        drop(stop_write);
    }))
}
