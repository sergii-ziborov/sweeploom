//! macOS application firewall: `socketfilterfw --getglobalstate`. It filters
//! per program, so the answer is a switch, not a per-port verdict.

use super::verdict::FirewallVerdict;

/// The global state of the application firewall.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum MacState {
    /// Off: nothing is filtered.
    Off,
    /// On: signed programs are let in, others are asked about.
    On,
    /// "Block all incoming connections" is set.
    BlockAll,
}

/// The application firewall as read.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct MacFirewall {
    state: MacState,
}

/// Read `Firewall is enabled. (State = 1)`. Also accepts the words alone.
#[cfg_attr(not(target_os = "macos"), allow(dead_code))]
pub(crate) fn parse_state(text: &str) -> Option<MacState> {
    if let Some((_, tail)) = text.split_once("State =") {
        let digits: String = tail
            .trim_start()
            .chars()
            .take_while(char::is_ascii_digit)
            .collect();
        return match digits.as_str() {
            "0" => Some(MacState::Off),
            "1" => Some(MacState::On),
            "2" => Some(MacState::BlockAll),
            _ => None,
        };
    }
    let lower = text.to_ascii_lowercase();
    if lower.contains("disabled") {
        Some(MacState::Off)
    } else if lower.contains("enabled") {
        Some(MacState::On)
    } else {
        None
    }
}

impl MacFirewall {
    /// A firewall in `state`.
    #[must_use]
    pub const fn new(state: MacState) -> Self {
        Self { state }
    }

    /// The same verdict for every port.
    #[must_use]
    pub fn verdict(&self) -> FirewallVerdict {
        match self.state {
            MacState::Off => FirewallVerdict::PerApp { on: false },
            MacState::On => FirewallVerdict::PerApp { on: true },
            MacState::BlockAll => FirewallVerdict::NoAllowRule,
        }
    }

    /// One line about where the verdict comes from.
    #[must_use]
    pub fn source(&self) -> String {
        let state = match self.state {
            MacState::Off => "off",
            MacState::On => "on",
            MacState::BlockAll => "on, blocking all incoming connections",
        };
        format!("macOS application firewall is {state} (socketfilterfw --getglobalstate).")
    }
}

/// Ask `socketfilterfw`. No administrator rights are needed to read the state.
#[cfg(target_os = "macos")]
pub(crate) fn load() -> super::Firewall {
    let output = std::process::Command::new("/usr/libexec/ApplicationFirewall/socketfilterfw")
        .arg("--getglobalstate")
        .output();
    let parsed = output
        .ok()
        .filter(|output| output.status.success())
        .and_then(|output| parse_state(&String::from_utf8_lossy(&output.stdout)));
    match parsed {
        Some(state) => super::Firewall::Mac(MacFirewall::new(state)),
        None => super::Firewall::Unavailable(
            "The application firewall state could not be read (socketfilterfw).".to_owned(),
        ),
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn the_state_number_decides() {
        assert_eq!(
            parse_state("Firewall is enabled. (State = 1)\n"),
            Some(MacState::On)
        );
        assert_eq!(
            parse_state("Firewall is disabled. (State = 0)"),
            Some(MacState::Off)
        );
        assert_eq!(
            parse_state("Firewall is set to block all incoming connections. (State = 2)"),
            Some(MacState::BlockAll)
        );
    }

    #[test]
    fn words_alone_and_garbage() {
        assert_eq!(parse_state("Firewall is enabled."), Some(MacState::On));
        assert_eq!(parse_state("The firewall is disabled"), Some(MacState::Off));
        assert_eq!(parse_state("State = 9"), None);
        assert_eq!(parse_state(""), None);
        assert_eq!(parse_state("permission denied"), None);
    }

    #[test]
    fn verdicts_follow_the_state() {
        assert_eq!(
            MacFirewall::new(MacState::On).verdict(),
            FirewallVerdict::PerApp { on: true }
        );
        assert_eq!(
            MacFirewall::new(MacState::Off).verdict(),
            FirewallVerdict::PerApp { on: false }
        );
        assert!(
            MacFirewall::new(MacState::BlockAll)
                .verdict()
                .stops_inbound()
        );
        assert!(
            MacFirewall::new(MacState::BlockAll)
                .source()
                .contains("blocking")
        );
    }
}
