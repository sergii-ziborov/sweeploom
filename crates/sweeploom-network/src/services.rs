//! Which Windows services a process hosts. `svchost.exe` is one image name
//! for dozens of services, so a connection table that shows only the name
//! cannot tell `Dnscache` from `BITS`. The list comes from the service control
//! manager and needs no administrator rights. A background thread reads it at
//! most every 30 s; callers only take the last list, so a slow or hung service
//! control manager never stalls a frame. Until the first read lands the list is
//! empty.

use std::collections::HashMap;
use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::{Arc, Mutex, PoisonError};
use std::thread;
use std::time::{Duration, Instant};

/// How long one read of the service list is reused.
const TTL: Duration = Duration::from_secs(30);

type Hosted = HashMap<u32, Vec<String>>;

/// The last list, and whether a thread is reading the next one.
struct Cache {
    last: Mutex<Option<(Instant, Arc<Hosted>)>>,
    loading: AtomicBool,
}

static CACHE: Cache = Cache::new();

#[cfg(windows)]
use crate::services_win::load;

/// Every other platform has no service host processes.
#[cfg(not(windows))]
fn load() -> Hosted {
    Hosted::new()
}

/// Clears `loading` when the reading thread ends, even by a panic.
struct Done<'a>(&'a AtomicBool);

impl Drop for Done<'_> {
    fn drop(&mut self) {
        self.0.store(false, Ordering::Release);
    }
}

impl Cache {
    const fn new() -> Self {
        Self {
            last: Mutex::new(None),
            loading: AtomicBool::new(false),
        }
    }

    /// The last list, at once. Starts a read on a background thread when it
    /// is older than [`TTL`] or missing and none is running.
    fn read(&'static self, load: fn() -> Hosted) -> Arc<Hosted> {
        let (fresh, held) = {
            let slot = self.last.lock().unwrap_or_else(PoisonError::into_inner);
            match slot.as_ref() {
                Some((at, hosted)) => (at.elapsed() < TTL, Arc::clone(hosted)),
                None => (false, Arc::default()),
            }
        };
        if !fresh && !self.loading.swap(true, Ordering::AcqRel) {
            let started = thread::Builder::new()
                .name("sweeploom-services".to_owned())
                .spawn(move || {
                    let _done = Done(&self.loading);
                    let list = Arc::new(load());
                    *self.last.lock().unwrap_or_else(PoisonError::into_inner) =
                        Some((Instant::now(), list));
                });
            if started.is_err() {
                self.loading.store(false, Ordering::Release);
            }
        }
        held
    }
}
/// Short names of the running services hosted by process `pid`, sorted. Empty
/// when it hosts none, the list cannot be read or its first read is still\n/// running.
#[must_use]
pub fn hosted_services(pid: u32) -> Vec<String> {
    let mut names = CACHE.read(load).get(&pid).cloned().unwrap_or_default();
    names.sort_by_key(|name| name.to_lowercase());
    names
}

/// `Dnscache`, or `Dnscache +2` when the process hosts more services.
#[must_use]
pub fn service_label(names: &[String]) -> Option<String> {
    let (first, rest) = names.split_first()?;
    Some(if rest.is_empty() {
        first.clone()
    } else {
        format!("{first} +{}", rest.len())
    })
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_label_names_the_first_service_and_counts_the_rest() {
        let names = |list: &[&str]| list.iter().map(|n| (*n).to_owned()).collect::<Vec<_>>();
        assert_eq!(service_label(&[]), None);
        assert_eq!(
            service_label(&names(&["Dnscache"])).as_deref(),
            Some("Dnscache")
        );
        assert_eq!(
            service_label(&names(&["BITS", "Schedule", "Themes"])).as_deref(),
            Some("BITS +2")
        );
    }

    fn slow_list() -> Hosted {
        thread::sleep(Duration::from_millis(400));
        Hosted::from([(7, vec!["Slow".to_owned()])])
    }

    #[test]
    fn a_slow_service_list_never_blocks_the_caller() {
        static SLOW: Cache = Cache::new();
        let asked = Instant::now();
        let first = SLOW.read(slow_list);
        let again = SLOW.read(slow_list);
        assert!(
            asked.elapsed() < Duration::from_millis(200),
            "the read runs on its own thread"
        );
        assert!(first.is_empty() && again.is_empty());
        let deadline = Instant::now() + Duration::from_secs(10);
        while SLOW.read(slow_list).get(&7).is_none() {
            assert!(Instant::now() < deadline, "the list never arrived");
            thread::sleep(Duration::from_millis(20));
        }
    }
    #[cfg(windows)]
    #[test]
    fn the_service_control_manager_lists_hosts_without_admin_rights() {
        let all = load();
        assert!(!all.is_empty(), "a Windows session always runs services");
        assert!(all.values().flatten().all(|name| !name.is_empty()));
        assert!(hosted_services(u32::MAX).is_empty());
    }
}
