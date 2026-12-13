//! What can be done about a port. Stopping a process the user owns is done
//! here; the actions that change the firewall or a service need administrator
//! rights and wait for the elevated helper, so they sit behind a trait.

use std::path::PathBuf;

use sweeploom_core::{NetProto, ProcessKey, ProcessSafetyClass};
use sweeploom_network::StopAccess;
use sweeploom_platform::{ProcessControlBackend, ProcessControlCapabilities};
use sweeploom_process::SysinfoProcessControl;

/// Why the elevated actions are disabled for now.
pub(crate) const HELPER_TIP: &str = "Needs the elevated helper, arrives with the Disks build";

/// What a port's action buttons are, in the order they appear.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(crate) enum Action {
    /// Open the owner in the Inspector, filtered to the port.
    Inspect,
    /// Copy `tcp 0.0.0.0:8080 (node.exe, pid 4242)`.
    Copy,
    /// End the owning process.
    StopProcess,
    /// Add a Windows Firewall block rule for the port or program.
    BlockPort,
    /// Stop the Windows service that owns the port.
    StopService,
    /// Disable the Windows service that owns the port.
    DisableService,
}

impl Action {
    /// Button label.
    pub(crate) const fn label(self) -> &'static str {
        match self {
            Self::Inspect => "Open in Inspector",
            Self::Copy => "Copy",
            Self::StopProcess => "Stop process\u{2026}",
            Self::BlockPort => "Block port\u{2026}",
            Self::StopService => "Stop service\u{2026}",
            Self::DisableService => "Disable service\u{2026}",
        }
    }
}

/// What an elevated action works on. The helper reads it once it exists.
#[allow(dead_code)]
#[derive(Clone, Debug)]
pub(crate) struct Target {
    pub proto: NetProto,
    pub port: u16,
    pub exe: Option<PathBuf>,
    pub services: Vec<String>,
}

/// The actions that need administrator rights, done by the elevated helper:
/// one UAC prompt per action, logged and reversible. Each returns what to tell
/// the user.
pub(crate) trait ElevatedActions {
    /// The helper can be reached.
    fn ready(&self) -> bool;
    /// Add an inbound block rule for the port.
    fn block_port(&self, target: &Target) -> Result<String, String>;
    /// Stop a Windows service.
    fn stop_service(&self, name: &str) -> Result<String, String>;
    /// Set a Windows service to disabled.
    fn disable_service(&self, name: &str) -> Result<String, String>;
}

/// Until the helper exists: nothing is ready and nothing is attempted.
#[derive(Clone, Copy, Debug, Default)]
pub(crate) struct NoHelper;

impl ElevatedActions for NoHelper {
    fn ready(&self) -> bool {
        false
    }

    fn block_port(&self, _: &Target) -> Result<String, String> {
        Err(HELPER_TIP.to_owned())
    }

    fn stop_service(&self, _: &str) -> Result<String, String> {
        Err(HELPER_TIP.to_owned())
    }

    fn disable_service(&self, _: &str) -> Result<String, String> {
        Err(HELPER_TIP.to_owned())
    }
}

/// Why a process is not offered for stopping.
#[derive(Clone, Debug, PartialEq, Eq)]
pub(crate) enum Refusal {
    /// A system process.
    System,
    /// One process that hosts many Windows services.
    SharedHost(usize),
    /// SweepLoom itself.
    Itself,
    /// Another user's, elevated or protected process.
    NeedsRights,
}

impl Refusal {
    /// The sentence shown next to the disabled button.
    pub(crate) fn text(&self) -> String {
        match self {
            Self::System => "A system process: SweepLoom does not stop these.".to_owned(),
            Self::SharedHost(count) => format!(
                "A shared service host running {count} {}: stopping it would stop all of them. Stop the service instead.",
                if *count == 1 { "service" } else { "services" }
            ),
            Self::Itself => "This is SweepLoom itself.".to_owned(),
            Self::NeedsRights => "Another user's, elevated or protected process: ending it needs administrator rights, which SweepLoom does not ask for.".to_owned(),
        }
    }
}

/// Image names that are never offered, with or without `.exe`.
const PROTECTED: &[&str] = &[
    "system",
    "registry",
    "smss",
    "csrss",
    "wininit",
    "winlogon",
    "services",
    "lsass",
    "lsm",
    "svchost",
    "init",
    "launchd",
    "systemd",
    "kernel_task",
    "loginwindow",
];

fn protected_name(name: &str) -> bool {
    let lower = name.to_ascii_lowercase();
    let stem = lower.strip_suffix(".exe").unwrap_or(&lower);
    PROTECTED.contains(&stem)
}

/// Decide whether the owner of a port may be stopped from here. Refuses
/// system and shared processes first, then asks what the OS allows.
pub(crate) fn stop_check(
    name: &str,
    class: ProcessSafetyClass,
    services: &[String],
    pid: u32,
    own_pid: u32,
    access: StopAccess,
) -> Result<(), Refusal> {
    if pid == own_pid {
        return Err(Refusal::Itself);
    }
    if !services.is_empty() {
        return Err(Refusal::SharedHost(services.len()));
    }
    let system = matches!(
        class,
        ProcessSafetyClass::SystemCritical | ProcessSafetyClass::SystemService
    );
    if system || protected_name(name) || pid <= 4 {
        return Err(Refusal::System);
    }
    match access {
        StopAccess::Allowed => Ok(()),
        StopAccess::Denied | StopAccess::Unknown => Err(Refusal::NeedsRights),
    }
}

/// Stop the process. Windows has no polite stop, so it ends the process;
/// elsewhere it asks with SIGTERM. The key guards against a reused pid.
pub(crate) fn stop(key: ProcessKey) -> Result<&'static str, String> {
    let control = SysinfoProcessControl::new();
    let polite = ProcessControlCapabilities::host().graceful_stop;
    let done = if polite {
        control.request_graceful_stop(key)
    } else {
        control.terminate(key)
    };
    done.map(|()| {
        if polite {
            "Asked the process to stop."
        } else {
            "Ended the process."
        }
    })
    .map_err(|error| error.to_string())
}

#[cfg(test)]
#[path = "actions_tests.rs"]
mod tests;
