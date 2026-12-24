//! Public service model and platform dispatch.

use std::time::SystemTime;

/// Current service state as reported by the Service Control Manager.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum ServiceStatus {
    /// Running.
    Running,
    /// Stopped.
    Stopped,
    /// Paused.
    Paused,
    /// Start is pending.
    StartPending,
    /// Stop is pending.
    StopPending,
    /// Another state, retained for forward compatibility.
    Other(u32),
}

impl ServiceStatus {
    /// Stable English label for the UI.
    #[must_use]
    pub const fn label(self) -> &'static str {
        match self {
            Self::Running => "Running",
            Self::Stopped => "Stopped",
            Self::Paused => "Paused",
            Self::StartPending => "Starting",
            Self::StopPending => "Stopping",
            Self::Other(_) => "Other",
        }
    }
}

/// Configured service start behavior.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum StartType {
    /// Automatic, including delayed automatic start.
    Automatic,
    /// Starts on demand.
    Manual,
    /// Disabled.
    Disabled,
    /// Boot driver.
    Boot,
    /// System driver.
    System,
    /// Another value, retained for forward compatibility.
    Other(u32),
}

impl StartType {
    /// Stable English label for the UI.
    #[must_use]
    pub const fn label(self) -> &'static str {
        match self {
            Self::Automatic => "Automatic",
            Self::Manual => "Manual",
            Self::Disabled => "Disabled",
            Self::Boot => "Boot",
            Self::System => "System",
            Self::Other(_) => "Other",
        }
    }
}

/// One local Windows service, including metadata unavailable from process enumeration alone.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct ServiceRecord {
    /// Stable short service name.
    pub name: String,
    /// Human-readable display name.
    pub display_name: String,
    /// Current state.
    pub status: ServiceStatus,
    /// Configured start behavior.
    pub start_type: StartType,
    /// Hosting process ID, or zero for a stopped service.
    pub pid: u32,
    /// Configured binary command. It may contain environment variables.
    pub command: String,
    /// Account under which the service runs.
    pub account: String,
    /// Names of services and load-order groups this service depends on.
    pub dependencies: Vec<String>,
    /// Description supplied by Windows, or empty when unavailable.
    pub description: String,
}

/// A point-in-time service listing. Rows survive partial metadata failures.
#[derive(Clone, Debug)]
pub struct ServiceReport {
    /// Services, sorted by display name.
    pub services: Vec<ServiceRecord>,
    /// Non-secret source failures; an empty list means a complete read.
    pub issues: Vec<String>,
    /// When this snapshot was taken.
    pub captured_at: SystemTime,
}

/// Read active and stopped local services without changing any service.
#[must_use]
pub fn service_inventory() -> ServiceReport {
    #[cfg(windows)]
    {
        super::services_win::load()
    }
    #[cfg(not(windows))]
    {
        ServiceReport {
            services: Vec::new(),
            issues: vec!["Windows services are not available on this operating system.".to_owned()],
            captured_at: SystemTime::now(),
        }
    }
}

/// Decode the double-NUL-terminated service dependency list.
#[must_use]
pub fn decode_multi_sz(units: &[u16]) -> Vec<String> {
    let mut out = Vec::new();
    let mut start = 0;
    for end in 0..=units.len() {
        if end != units.len() && units[end] != 0 {
            continue;
        }
        if end == start {
            break;
        }
        out.push(String::from_utf16_lossy(&units[start..end]));
        start = end + 1;
    }
    out
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn dependencies_decode_without_the_empty_group_sentinel() {
        assert_eq!(decode_multi_sz(&[66, 73, 84, 83, 0, 0]), vec!["BITS"]);
        assert_eq!(decode_multi_sz(&[65, 0, 66, 67, 0, 0]), vec!["A", "BC"]);
        assert!(decode_multi_sz(&[]).is_empty());
    }

    #[test]
    fn labels_cover_all_explicit_states() {
        assert_eq!(ServiceStatus::Running.label(), "Running");
        assert_eq!(ServiceStatus::Stopped.label(), "Stopped");
        assert_eq!(ServiceStatus::Other(99).label(), "Other");
        assert_eq!(StartType::Automatic.label(), "Automatic");
        assert_eq!(StartType::Manual.label(), "Manual");
        assert_eq!(StartType::Disabled.label(), "Disabled");
    }

    #[cfg(windows)]
    #[test]
    fn live_service_list_has_real_states_and_names() {
        let report = service_inventory();
        assert!(!report.services.is_empty(), "{:?}", report.issues);
        assert!(
            report
                .services
                .iter()
                .any(|service| !service.name.is_empty())
        );
        assert!(
            report
                .services
                .iter()
                .any(|service| service.status == ServiceStatus::Running)
        );
    }
}
