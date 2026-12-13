//! The inbound decision of the local Windows Firewall policy for one
//! listening socket: its rules and the switches of its three profiles.

use super::Listener;
use super::verdict::FirewallVerdict;
use super::winrule::{DOMAIN, Match, PRIVATE, PUBLIC, Remote, WinRule};

/// Default of one network profile.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(crate) struct Profile {
    pub enabled: bool,
    pub block_inbound: bool,
}

/// The rules and profile switches of the local policy.
#[derive(Clone, Debug, Default)]
pub struct WinPolicy {
    rules: Vec<WinRule>,
    /// Domain, private, public.
    profiles: [Option<Profile>; 3],
}

impl WinPolicy {
    pub(crate) fn new(rules: Vec<WinRule>, profiles: [Profile; 3]) -> Self {
        Self {
            rules,
            profiles: profiles.map(Some),
        }
    }

    /// Number of rules read, for the "N rules" caption.
    #[must_use]
    pub fn rule_count(&self) -> usize {
        self.rules.len()
    }

    /// The inbound decision for `listener`. Profiles that are switched off do
    /// not count; with every profile off the firewall is off. Which profile
    /// is active is not asked, so each enabled profile is judged on its own
    /// (a block rule decides only for the profiles it covers) and the most
    /// exposed result is reported. Within a profile a block rule wins over an
    /// allow rule, as in Windows.
    #[must_use]
    pub fn verdict(&self, listener: &Listener) -> FirewallVerdict {
        let mut found: Option<FirewallVerdict> = None;
        for (bit, profile) in [DOMAIN, PRIVATE, PUBLIC].into_iter().zip(&self.profiles) {
            let profile = profile.unwrap_or(Profile {
                enabled: true,
                block_inbound: true,
            });
            if !profile.enabled {
                continue;
            }
            let verdict = self.on_profile(bit, profile.block_inbound, listener);
            if found
                .as_ref()
                .is_none_or(|best| reach(&verdict) > reach(best))
            {
                found = Some(verdict);
            }
        }
        found.unwrap_or(FirewallVerdict::Off)
    }

    /// The decision of one profile, `bit`.
    fn on_profile(&self, bit: u8, block_default: bool, listener: &Listener) -> FirewallVerdict {
        let mut hits: Vec<&WinRule> = Vec::new();
        let mut undecided = false;
        for rule in self.rules.iter().filter(|rule| rule.applies(bit)) {
            match rule.matches(listener) {
                Match::Yes => hits.push(rule),
                Match::NeedsProgram => undecided = true,
                Match::No => {}
            }
        }
        if let Some(block) = hits.iter().find(|rule| !rule.allow) {
            return FirewallVerdict::Blocked {
                rule: block.shown(),
            };
        }
        let allows = || hits.iter().filter(|rule| rule.allow);
        let best = allows()
            .find(|rule| rule.remote == Remote::Any)
            .or_else(|| allows().find(|rule| rule.remote == Remote::Custom))
            .or_else(|| allows().next());
        match best {
            Some(rule) => FirewallVerdict::Allowed {
                rule: rule.shown(),
                subnet_only: rule.remote == Remote::Local,
            },
            None if undecided => FirewallVerdict::Unknown(
                "the program of this port could not be read, so rules for programs cannot be matched"
                    .to_owned(),
            ),
            None if block_default => FirewallVerdict::NoAllowRule,
            None => FirewallVerdict::DefaultAllow,
        }
    }
}

/// How far a verdict lets traffic in; the policy reports the highest of its
/// profiles. What cannot be judged ranks with an open default: the cautious
/// reading.
fn reach(verdict: &FirewallVerdict) -> u8 {
    match verdict {
        FirewallVerdict::Allowed {
            subnet_only: false, ..
        } => 5,
        FirewallVerdict::DefaultAllow | FirewallVerdict::Unknown(_) => 4,
        FirewallVerdict::Allowed { .. } => 2,
        FirewallVerdict::Blocked { .. } => 1,
        FirewallVerdict::NoAllowRule | FirewallVerdict::Off | FirewallVerdict::PerApp { .. } => 0,
    }
}

#[cfg(test)]
#[path = "winpolicy_tests.rs"]
mod tests;

#[cfg(test)]
#[path = "winpolicy_profile_tests.rs"]
mod profile_tests;
