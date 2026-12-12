//! Open ports: where each listener is bound, what the firewall says about it
//! and how far it can plausibly be reached from. The inventory of sockets is
//! the crate's existing one; this module adds the judgement.

mod firewall;
mod known;
#[cfg_attr(not(target_os = "linux"), allow(dead_code))]
mod linux_fw;
#[cfg_attr(not(target_os = "linux"), allow(dead_code))]
mod linux_fw_parse;
mod mac_fw;
mod scope;
mod verdict;
mod winpath;
mod winpolicy;
#[cfg(windows)]
mod winreg;
mod winrule;

pub use firewall::{Firewall, Listener, firewall};
pub use known::{is_admin_port, known_port_name};
pub use linux_fw::LinuxFirewall;
pub use mac_fw::{MacFirewall, MacState};
pub use scope::{Scope, scope_of};
pub use verdict::{Assessment, Exposure, FirewallVerdict, assess};
pub use winpolicy::WinPolicy;

impl WinPolicy {
    /// A policy from rule texts such as
    /// `v2.31|Action=Allow|Active=TRUE|Dir=In|Protocol=6|LPort=80|Name=Web|`,
    /// all three profiles on and blocking inbound by default. For tests and
    /// the screen shot tour.
    #[must_use]
    pub fn from_rules(texts: &[&str]) -> Self {
        let on = winpolicy::Profile {
            enabled: true,
            block_inbound: true,
        };
        let env = |name: &str| std::env::var(name).ok();
        let rules = texts
            .iter()
            .filter_map(|text| winrule::parse_rule(text, &env))
            .collect();
        Self::new(rules, [on; 3])
    }
}
