//! Scripted event lists for tests and shots, and a fake listener that plays them. Deterministic:
//! every list is built from the time you give it. Addresses are `02:00:00:...`, networks are
//! `HomeNet` and `CafeGuest`.

use std::sync::Arc;
use std::sync::atomic::{AtomicBool, Ordering};
use std::time::{Duration, SystemTime};

use super::{Backend, Event, Frame, Handle, Mac, Pmf, Security, Sink, Ssid, Stamped, Status};

/// The access point of `HomeNet`.
pub const AP: Mac = Mac([0x02, 0, 0, 0, 0, 0x01]);
/// A second access point of `HomeNet`.
pub const AP2: Mac = Mac([0x02, 0, 0, 0, 0, 0x02]);
/// This computer.
pub const OWN: Mac = Mac([0x02, 0, 0, 0, 0, 0x0a]);
/// The interface of every script.
pub const IFACE: &str = "wlan0";

fn at(base: SystemTime, secs: u64) -> SystemTime {
    base + Duration::from_secs(secs)
}

fn stamp(base: SystemTime, secs: u64, event: Event) -> Stamped {
    Stamped {
        at: at(base, secs),
        event,
    }
}

fn connected(ssid: &str, bssid: Mac, security: Security, pmf: Pmf) -> Event {
    Event::Connected {
        iface: IFACE.to_owned(),
        ssid: Some(Ssid(ssid.as_bytes().to_vec())),
        bssid: Some(bssid),
        security,
        pmf,
    }
}

fn disconnected(
    by_ap: Option<bool>,
    reason: Option<u16>,
    os_code: Option<u32>,
    os_text: Option<&str>,
) -> Event {
    Event::Disconnected {
        iface: IFACE.to_owned(),
        bssid: Some(AP),
        by_ap,
        reason,
        os_code,
        os_text: os_text.map(str::to_owned),
    }
}

fn frame(frame: Frame, reason: u16, protected: bool, dropped: bool) -> Event {
    Event::Mgmt {
        iface: IFACE.to_owned(),
        frame,
        sa: AP,
        da: OWN,
        bssid: AP,
        reason: Some(reason),
        protected,
        unprotected_dropped: dropped,
        monitor: false,
    }
}

/// Windows: three drops with a good signal in 8 minutes, each "disconnected by the driver" (no
/// reason, nobody named).
#[must_use]
pub fn win_drops(base: SystemTime) -> Vec<Stamped> {
    let mut out = vec![stamp(
        base,
        0,
        connected("HomeNet", AP, Security::Wpa2Personal, Pmf::Unknown),
    )];
    for (n, secs) in [(1, 120_u64), (2, 300), (3, 480)] {
        out.push(stamp(
            base,
            secs - 5,
            Event::Signal {
                iface: IFACE.to_owned(),
                quality: 82,
            },
        ));
        out.push(stamp(
            base,
            secs,
            disconnected(
                None,
                None,
                Some(229_387),
                Some("The network is disconnected by the driver"),
            ),
        ));
        out.push(stamp(
            base,
            secs + 4 + n,
            connected("HomeNet", AP, Security::Wpa2Personal, Pmf::Unknown),
        ));
    }
    out
}

/// Linux: WPA3 with PMF Required, and three forged deauthentication frames dropped in 40 seconds.
#[must_use]
pub fn linux_unprot(base: SystemTime) -> Vec<Stamped> {
    let mut out = vec![
        stamp(
            base,
            0,
            Event::Own {
                iface: IFACE.to_owned(),
                mac: OWN,
            },
        ),
        stamp(
            base,
            0,
            connected("HomeNet", AP, Security::Wpa3Personal, Pmf::Required),
        ),
    ];
    for secs in [10, 25, 40] {
        out.push(stamp(base, secs, frame(Frame::Deauth, 7, false, true)));
    }
    out
}

/// Linux: the access point disconnects this computer four times in 6 minutes, reason 7, PMF Off.
#[must_use]
pub fn linux_frames(base: SystemTime) -> Vec<Stamped> {
    let mut out = vec![
        stamp(
            base,
            0,
            Event::Own {
                iface: IFACE.to_owned(),
                mac: OWN,
            },
        ),
        stamp(
            base,
            0,
            connected("HomeNet", AP, Security::Wpa2Personal, Pmf::Off),
        ),
    ];
    for secs in [60_u64, 150, 250, 350] {
        out.push(stamp(base, secs, frame(Frame::Deauth, 7, false, false)));
        out.push(stamp(
            base,
            secs,
            disconnected(Some(true), Some(7), None, None),
        ));
        out.push(stamp(
            base,
            secs + 3,
            connected("HomeNet", AP, Security::Wpa2Personal, Pmf::Off),
        ));
    }
    out
}

/// macOS: `HomeNet` was WPA3 on a known access point; after a drop it comes back as WPA2 through a
/// locally administered address.
#[must_use]
pub fn mac_twin(base: SystemTime) -> Vec<Stamped> {
    let twin = Mac([0x06, 0, 0, 0, 0, 0x77]);
    let mut out = Vec::new();
    for n in 0..3_u64 {
        out.push(stamp(
            base,
            n * 3_600,
            connected("HomeNet", AP, Security::Wpa3Personal, Pmf::Required),
        ));
    }
    out.push(stamp(
        base,
        10_800 + 30,
        disconnected(None, None, None, None),
    ));
    out.push(stamp(
        base,
        10_800 + 50,
        connected("HomeNet", twin, Security::Wpa2Personal, Pmf::Unknown),
    ));
    out
}

/// A normal roam to a second access point of the same network: no alert.
#[must_use]
pub fn roam_ok(base: SystemTime) -> Vec<Stamped> {
    let roam = |start, bssid| Event::Roam {
        iface: IFACE.to_owned(),
        start,
        bssid,
    };
    vec![
        stamp(
            base,
            0,
            connected("HomeNet", AP, Security::Wpa2Personal, Pmf::Capable),
        ),
        stamp(base, 100, roam(true, Some(AP2))),
        stamp(base, 101, disconnected(None, None, None, None)),
        stamp(base, 102, roam(false, Some(AP2))),
        stamp(
            base,
            102,
            connected("HomeNet", AP2, Security::Wpa2Personal, Pmf::Capable),
        ),
    ]
}

/// The computer sleeps and wakes: a disconnect that is not an alert.
#[must_use]
pub fn sleep_ok(base: SystemTime) -> Vec<Stamped> {
    vec![
        stamp(
            base,
            0,
            connected("HomeNet", AP, Security::Wpa2Personal, Pmf::Unknown),
        ),
        stamp(base, 100, Event::Power { sleeping: true }),
        stamp(base, 101, disconnected(None, None, Some(229_387), None)),
        stamp(base, 900, Event::Power { sleeping: false }),
        stamp(
            base,
            905,
            connected("HomeNet", AP, Security::Wpa2Personal, Pmf::Unknown),
        ),
    ]
}

/// Play `events` into `sink` on a thread named "sweeploom-wifi-fake", after a `Listening` status.
/// Dropping the handle stops the thread and joins it.
pub fn start(events: Vec<Stamped>, sink: Sink) -> Handle {
    let stop = Arc::new(AtomicBool::new(false));
    let flag = Arc::clone(&stop);
    let thread = std::thread::Builder::new()
        .name("sweeploom-wifi-fake".to_owned())
        .spawn(move || {
            let status = Status::Listening(Backend::LinuxNl80211);
            sink(Stamped {
                at: SystemTime::now(),
                event: Event::Status(status),
            });
            for event in events {
                if flag.load(Ordering::Relaxed) {
                    return;
                }
                sink(event);
            }
            while !flag.load(Ordering::Relaxed) {
                std::thread::park_timeout(Duration::from_millis(50));
            }
        });
    Handle::new(move || {
        stop.store(true, Ordering::Relaxed);
        if let Ok(thread) = thread {
            thread.thread().unpark();
            let _ = thread.join();
        }
    })
}

#[cfg(test)]
#[path = "fake_tests.rs"]
mod tests;
