//! The host firewall as SweepLoom can read it without administrator rights,
//! loaded on a background thread and cached. A caller never waits: until the
//! first read lands the state is [`Firewall::Loading`].

use std::path::Path;
use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::{Arc, Mutex, PoisonError};
use std::thread;
use std::time::{Duration, Instant};

use sweeploom_core::NetProto;

use super::linux_fw::LinuxFirewall;
use super::mac_fw::MacFirewall;
use super::verdict::FirewallVerdict;
use super::winpolicy::WinPolicy;

/// How long one read is reused. Rules change rarely; a read costs a few
/// hundred registry values.
const TTL: Duration = Duration::from_secs(30);

/// One listening socket, as far as a firewall rule cares.
#[derive(Clone, Copy, Debug)]
pub struct Listener<'a> {
    /// Transport protocol.
    pub proto: NetProto,
    /// Local port.
    pub port: u16,
    /// Owner pid.
    pub pid: u32,
    /// Owner image name, as the process list shows it.
    pub process: &'a str,
    /// Program image, when known.
    pub exe: Option<&'a Path>,
    /// Windows services the process hosts (`svchost` only).
    pub services: &'a [String],
}

/// The firewall state of this computer.
#[derive(Clone, Debug)]
pub enum Firewall {
    /// The first read has not finished.
    Loading,
    /// Windows Firewall policy.
    Windows(WinPolicy),
    /// ufw and nftables, read-only.
    Linux(LinuxFirewall),
    /// macOS application firewall.
    Mac(MacFirewall),
    /// No firewall state on this platform or edition; the text says why.
    Unavailable(String),
}

impl Firewall {
    /// The inbound verdict for `listener`.
    #[must_use]
    pub fn verdict(&self, listener: &Listener) -> FirewallVerdict {
        match self {
            Self::Loading => FirewallVerdict::Unknown("still reading the rules".to_owned()),
            Self::Windows(policy) => policy.verdict(listener),
            Self::Linux(firewall) => firewall.verdict(listener),
            Self::Mac(firewall) => firewall.verdict(),
            Self::Unavailable(why) => FirewallVerdict::Unknown(why.clone()),
        }
    }

    /// One line about where the verdicts come from.
    #[must_use]
    pub fn source(&self) -> String {
        match self {
            Self::Loading => "Reading the firewall rules\u{2026}".to_owned(),
            Self::Windows(policy) => format!(
                "Windows Firewall policy store, {} rules read without administrator rights.",
                policy.rule_count()
            ),
            Self::Linux(firewall) => firewall.source(),
            Self::Mac(firewall) => firewall.source(),
            Self::Unavailable(why) => why.clone(),
        }
    }

    /// True until the first read lands.
    #[must_use]
    pub const fn is_loading(&self) -> bool {
        matches!(self, Self::Loading)
    }
}

/// The last read and whether a thread is reading the next one.
struct Cache {
    last: Mutex<Option<(Instant, Arc<Firewall>)>>,
    loading: AtomicBool,
}

static CACHE: Cache = Cache {
    last: Mutex::new(None),
    loading: AtomicBool::new(false),
};

/// Clears `loading` when the reading thread ends, even by a panic.
struct Done<'a>(&'a AtomicBool);

impl Drop for Done<'_> {
    fn drop(&mut self) {
        self.0.store(false, Ordering::Release);
    }
}

impl Cache {
    fn read(&'static self, load: fn() -> Firewall) -> Arc<Firewall> {
        let (fresh, held) = {
            let slot = self.last.lock().unwrap_or_else(PoisonError::into_inner);
            match slot.as_ref() {
                Some((at, state)) => (at.elapsed() < TTL, Arc::clone(state)),
                None => (false, Arc::new(Firewall::Loading)),
            }
        };
        if !fresh && !self.loading.swap(true, Ordering::AcqRel) {
            let started = thread::Builder::new()
                .name("sweeploom-firewall".to_owned())
                .spawn(move || {
                    let _done = Done(&self.loading);
                    let state = Arc::new(load());
                    *self.last.lock().unwrap_or_else(PoisonError::into_inner) =
                        Some((Instant::now(), state));
                });
            if started.is_err() {
                self.loading.store(false, Ordering::Release);
            }
        }
        held
    }
}

/// The firewall state, at once. The first call starts a read on a background
/// thread and returns [`Firewall::Loading`]; later calls return the last read
/// and refresh it when it is older than half a minute.
#[must_use]
pub fn firewall() -> Arc<Firewall> {
    CACHE.read(load)
}

fn load() -> Firewall {
    #[cfg(windows)]
    {
        super::winreg::load()
    }
    #[cfg(target_os = "linux")]
    {
        super::linux_fw::load()
    }
    #[cfg(target_os = "macos")]
    {
        super::mac_fw::load()
    }
    #[cfg(not(any(windows, target_os = "linux", target_os = "macos")))]
    {
        Firewall::Unavailable("No firewall reader for this platform.".to_owned())
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn slow() -> Firewall {
        thread::sleep(Duration::from_millis(400));
        Firewall::Unavailable("slow".to_owned())
    }

    #[test]
    fn a_slow_read_never_blocks_the_caller() {
        static SLOW: Cache = Cache {
            last: Mutex::new(None),
            loading: AtomicBool::new(false),
        };
        let asked = Instant::now();
        let first = SLOW.read(slow);
        assert!(first.is_loading());
        assert!(asked.elapsed() < Duration::from_millis(200));
        let deadline = Instant::now() + Duration::from_secs(10);
        while SLOW.read(slow).is_loading() {
            assert!(Instant::now() < deadline, "the read never finished");
            thread::sleep(Duration::from_millis(20));
        }
    }

    #[test]
    fn states_without_rules_say_unknown_with_a_reason() {
        let listener = Listener {
            proto: NetProto::Tcp,
            port: 80,
            pid: 100,
            process: "app.exe",
            exe: None,
            services: &[],
        };
        for state in [
            Firewall::Loading,
            Firewall::Unavailable("not here".to_owned()),
        ] {
            assert!(matches!(
                state.verdict(&listener),
                FirewallVerdict::Unknown(_)
            ));
            assert!(!state.source().is_empty());
        }
    }
}
