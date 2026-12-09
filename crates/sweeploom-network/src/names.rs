//! Reverse names for peer addresses. Lookup never runs on the UI thread.

use std::collections::{HashMap, HashSet};
use std::net::IpAddr;
use std::sync::Mutex;
use std::time::{Duration, Instant};

/// Label for this machine's own addresses.
pub(crate) const LOOPBACK: &str = if cfg!(target_os = "macos") {
    "this Mac"
} else {
    "this computer"
};

/// Reverse-DNS worker threads.
const WORKERS: usize = 2;

/// Where a displayed host name came from.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash)]
pub enum NameSource {
    /// A fixed label: this computer or the local link.
    Local,
    /// A cached reverse DNS (PTR) answer.
    ReverseDns,
    /// The operator of a published address range.
    Owner,
    /// No name is known; the address itself is shown.
    Address,
}

struct Hit {
    name: Option<String>,
    at: Instant,
}

struct State {
    cache: HashMap<IpAddr, Hit>,
    queue: Vec<IpAddr>,
    queued: HashSet<IpAddr>,
}

static STATE: Mutex<Option<State>> = Mutex::new(None);

/// Display name. Starts a background lookup when the address is still numeric.
pub(super) fn present(host: &str) -> String {
    match host.parse::<IpAddr>() {
        Ok(ip) => present_ip(ip),
        Err(_) => host.to_owned(),
    }
}

/// Display name of an address, as [`present`].
pub(super) fn present_ip(ip: IpAddr) -> String {
    if let Some(label) = literal_ip(ip) {
        return label.to_owned();
    }
    if let Some(name) = cached_name(ip) {
        return name;
    }
    enqueue(ip);
    super::nets::owner(ip)
        .map(str::to_owned)
        .unwrap_or_else(|| ip.to_string())
}

/// Which source the current display name of `ip` comes from. Never starts a lookup.
#[must_use]
pub fn name_source(ip: IpAddr) -> NameSource {
    if literal_ip(ip).is_some() {
        NameSource::Local
    } else if cached_name(ip).is_some() {
        NameSource::ReverseDns
    } else if super::nets::owner(ip).is_some() {
        NameSource::Owner
    } else {
        NameSource::Address
    }
}

fn literal_ip(ip: IpAddr) -> Option<&'static str> {
    if ip.is_loopback() {
        return Some(LOOPBACK);
    }
    if link_local(ip) {
        return Some("local link");
    }
    None
}

fn link_local(ip: IpAddr) -> bool {
    match ip {
        IpAddr::V4(addr) => addr.octets()[0] == 169 && addr.octets()[1] == 254,
        IpAddr::V6(addr) => (addr.segments()[0] & 0xffc0) == 0xfe80,
    }
}

fn cached_name(ip: IpAddr) -> Option<String> {
    let guard = STATE.lock().ok()?;
    let hit = guard.as_ref()?.cache.get(&ip)?;
    if !fresh(hit) {
        return None;
    }
    hit.name.clone()
}

fn enqueue(ip: IpAddr) {
    let Ok(mut guard) = STATE.lock() else {
        return;
    };
    let state = guard.get_or_insert_with(|| {
        for _ in 0..WORKERS {
            std::thread::Builder::new()
                .name("sweeploom-ptr".into())
                .spawn(worker)
                .ok();
        }
        State {
            cache: HashMap::new(),
            queue: Vec::new(),
            queued: HashSet::new(),
        }
    });
    if state.cache.get(&ip).is_some_and(fresh) || !state.queued.insert(ip) {
        return;
    }
    state.queue.push(ip);
}

fn fresh(hit: &Hit) -> bool {
    let ttl = if hit.name.is_some() {
        Duration::from_secs(30 * 60)
    } else {
        Duration::from_secs(2 * 60)
    };
    hit.at.elapsed() <= ttl
}

fn worker() {
    #[cfg(windows)]
    super::names_win::init();
    loop {
        let next = STATE
            .lock()
            .ok()
            .and_then(|mut guard| guard.as_mut().and_then(|state| state.queue.pop()));
        let Some(ip) = next else {
            std::thread::sleep(Duration::from_millis(250));
            continue;
        };
        let name = lookup(ip);
        if let Ok(mut guard) = STATE.lock()
            && let Some(state) = guard.as_mut()
        {
            state.queued.remove(&ip);
            state.cache.insert(
                ip,
                Hit {
                    name,
                    at: Instant::now(),
                },
            );
        }
    }
}

fn lookup(ip: IpAddr) -> Option<String> {
    #[cfg(windows)]
    let raw = super::names_win::lookup(ip);
    #[cfg(any(target_os = "linux", target_os = "macos"))]
    let raw = super::names_unix::lookup(ip);
    #[cfg(not(any(windows, target_os = "linux", target_os = "macos")))]
    let raw: Option<String> = None;
    clean(raw?)
}

/// Trim the root dot; numeric answers are not names.
pub(crate) fn clean(raw: String) -> Option<String> {
    let name = raw.trim_end_matches('.');
    if name.is_empty() || name.parse::<IpAddr>().is_ok() {
        return None;
    }
    Some(name.to_owned())
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn special_addresses_do_not_start_a_lookup() {
        assert_eq!(present("127.0.0.1"), LOOPBACK);
        assert_eq!(present("::1"), LOOPBACK);
        assert_eq!(present("fe80::1"), "local link");
        assert_eq!(present("169.254.1.1"), "local link");
        assert_eq!(present("api.example"), "api.example");
        assert_eq!(name_source("127.0.0.1".parse().unwrap()), NameSource::Local);
    }

    #[test]
    fn loopback_label_per_os() {
        let expected = if cfg!(target_os = "macos") {
            "this Mac"
        } else {
            "this computer"
        };
        assert_eq!(LOOPBACK, expected);
    }

    #[test]
    fn owner_ranges_and_bare_addresses_name_their_source() {
        assert_eq!(name_source("17.1.2.3".parse().unwrap()), NameSource::Owner);
        assert_eq!(
            name_source("192.0.2.7".parse().unwrap()),
            NameSource::Address
        );
        assert_eq!(
            clean("example.com.".to_owned()).as_deref(),
            Some("example.com")
        );
        assert_eq!(clean("10.0.0.1".to_owned()), None);
    }
}
