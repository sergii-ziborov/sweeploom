//! Which Windows services a process hosts. `svchost.exe` is one image name
//! for dozens of services, so a connection table that shows only the name
//! cannot tell `Dnscache` from `BITS`. The list comes from the service control
//! manager and needs no administrator rights. It is read at most every 30 s.

use std::collections::HashMap;
use std::sync::{Arc, Mutex, PoisonError};
use std::time::{Duration, Instant};

/// How long one read of the service list is reused.
const TTL: Duration = Duration::from_secs(30);

type Hosted = HashMap<u32, Vec<String>>;

static CACHE: Mutex<Option<(Instant, Arc<Hosted>)>> = Mutex::new(None);

#[cfg(windows)]
use crate::services_win::load;

/// Every other platform has no service host processes.
#[cfg(not(windows))]
fn load() -> Hosted {
    Hosted::new()
}

fn current() -> Arc<Hosted> {
    let mut slot = CACHE.lock().unwrap_or_else(PoisonError::into_inner);
    if let Some((at, hosted)) = slot.as_ref()
        && at.elapsed() < TTL
    {
        return Arc::clone(hosted);
    }
    let fresh = Arc::new(load());
    *slot = Some((Instant::now(), Arc::clone(&fresh)));
    fresh
}

/// Short names of the running services hosted by process `pid`, sorted. Empty
/// when it hosts none or the list cannot be read.
#[must_use]
pub fn hosted_services(pid: u32) -> Vec<String> {
    let mut names = current().get(&pid).cloned().unwrap_or_default();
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

    #[cfg(windows)]
    #[test]
    fn the_service_control_manager_lists_hosts_without_admin_rights() {
        let all = load();
        assert!(!all.is_empty(), "a Windows session always runs services");
        assert!(all.values().flatten().all(|name| !name.is_empty()));
        assert!(hosted_services(u32::MAX).is_empty());
    }
}
