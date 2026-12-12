//! Wi-Fi link events: who connected, who dropped, and (where the OS says) why. Frozen contract
//! (W2-0). Owner: package W2 for the backends.
//!
//! The listeners are event-driven and read-only: no polling loop, no scan, no change of the link.
//! Other OSes answer `Unsupported`.

use std::fmt;
use std::io;

// The parsers are pure and cfg-free so every OS tests them; each is used by one or two backends.
#[cfg_attr(not(windows), allow(dead_code))]
mod evt_xml;
#[cfg(any(test, feature = "fake"))]
pub mod fake;
mod handle;
#[cfg_attr(not(any(windows, target_os = "linux")), allow(dead_code))]
mod ieee;
#[cfg(target_os = "linux")]
mod linux;
#[cfg_attr(not(target_os = "linux"), allow(dead_code))]
mod linux_mon;
#[cfg(target_os = "linux")]
mod linux_sock;
#[cfg(target_os = "macos")]
mod mac;
#[cfg_attr(not(target_os = "macos"), allow(dead_code))]
mod mac_log;
#[cfg(target_os = "macos")]
mod mac_stream;
#[cfg_attr(not(target_os = "linux"), allow(dead_code))]
mod nl;
#[cfg_attr(not(target_os = "linux"), allow(dead_code))]
mod nl80211;
#[cfg(test)]
#[path = "../tests_fixtures.rs"]
mod tests_fixtures;
mod text;
mod types;
#[cfg(windows)]
mod win;
#[cfg(windows)]
mod win_log;
#[cfg_attr(not(windows), allow(dead_code))]
mod win_map;
#[cfg(windows)]
mod win_query;

pub use handle::Handle;
pub use text::reason_text;
pub use types::{Backend, Event, Frame, Options, Pmf, Security, Stamped, Status};

/// A hardware address.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash)]
pub struct Mac(pub [u8; 6]);

impl Mac {
    /// Bit 0x02 of the first byte: the address was assigned locally, not by the manufacturer.
    #[must_use]
    pub const fn locally_administered(self) -> bool {
        self.0[0] & 0x02 != 0
    }
}

impl fmt::Display for Mac {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        let b = self.0;
        write!(
            f,
            "{:02x}:{:02x}:{:02x}:{:02x}:{:02x}:{:02x}",
            b[0], b[1], b[2], b[3], b[4], b[5]
        )
    }
}

/// A network name: up to 32 bytes, not always text.
#[derive(Clone, Debug, PartialEq, Eq, Hash)]
pub struct Ssid(pub Vec<u8>);

impl fmt::Display for Ssid {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.write_str(&String::from_utf8_lossy(&self.0))
    }
}

/// Where events go. Called from OS or listener threads: it must not block.
pub type Sink = Box<dyn Fn(Stamped) + Send + Sync>;

#[cfg_attr(
    any(windows, target_os = "linux", target_os = "macos"),
    allow(dead_code)
)]
pub(crate) fn unsupported() -> io::Error {
    io::Error::new(
        io::ErrorKind::Unsupported,
        "Wi-Fi events are not built for this OS yet",
    )
}

/// Start the OS listener.
pub fn start(opts: Options, sink: Sink) -> io::Result<Handle> {
    #[cfg(windows)]
    return win::start(opts, sink);
    #[cfg(target_os = "linux")]
    return linux::start(opts, sink);
    #[cfg(target_os = "macos")]
    return mac::start(opts, sink);
    #[cfg(not(any(windows, target_os = "linux", target_os = "macos")))]
    {
        let _ = (opts, sink);
        Err(unsupported())
    }
}

#[cfg(test)]
#[path = "tests_mod.rs"]
mod tests;
