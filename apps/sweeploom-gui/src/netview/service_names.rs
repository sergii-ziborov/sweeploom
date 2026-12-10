//! `svchost.exe` is one name for dozens of Windows services. The flows table
//! names the services a svchost process hosts: `svchost · Dnscache`.

use sweeploom_network::service_label;

#[cfg(test)]
thread_local! {
    /// Test stand-in for the service control manager: pid to services.
    pub(super) static FAKE: std::cell::RefCell<std::collections::HashMap<u32, Vec<String>>> =
        std::cell::RefCell::default();
}

/// True for the shared service host.
fn is_svchost(name: &str) -> bool {
    name.eq_ignore_ascii_case("svchost.exe") || name.eq_ignore_ascii_case("svchost")
}

/// Services hosted by `pid` when it is `svchost`; empty for every other
/// process, or when the list is not readable.
#[must_use]
pub(super) fn hosted(name: &str, pid: u32) -> Vec<String> {
    if !is_svchost(name) {
        return Vec::new();
    }
    #[cfg(test)]
    if let Some(found) = FAKE.with(|fake| fake.borrow().get(&pid).cloned()) {
        return found;
    }
    sweeploom_network::hosted_services(pid)
}

/// The process as the table names it: `node.exe`, or `svchost · Dnscache`
/// (`svchost · BITS +2` when it hosts several services).
#[must_use]
pub(super) fn display(name: &str, hosted: &[String]) -> String {
    match service_label(hosted) {
        Some(label) => {
            let stem = name.strip_suffix(".exe").unwrap_or(name);
            format!("{stem} \u{00b7} {label}")
        }
        None => name.to_owned(),
    }
}

/// Everything the hover says about the hosted services, one per line.
#[must_use]
pub(super) fn listing(hosted: &[String]) -> Option<String> {
    const MAX: usize = 12;
    if hosted.is_empty() {
        return None;
    }
    let mut lines: Vec<String> = hosted.iter().take(MAX).cloned().collect();
    if hosted.len() > MAX {
        lines.push(format!("+{} more", hosted.len() - MAX));
    }
    Some(format!("Hosts: {}", lines.join(", ")))
}
