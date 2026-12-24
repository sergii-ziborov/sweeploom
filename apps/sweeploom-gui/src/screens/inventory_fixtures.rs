//! Fixed local-only inventory data for layout tests and screenshot tours.

use std::path::PathBuf;
use std::time::SystemTime;
#[cfg(test)]
use std::time::UNIX_EPOCH;

use sweeploom_inventory::{
    ServiceRecord, ServiceReport, ServiceStatus, StartType, StartupEntry, StartupReport,
    StartupScope, StartupSource,
};

#[cfg(test)]
pub(crate) fn empty_startup() -> StartupReport {
    StartupReport {
        entries: Vec::new(),
        issues: Vec::new(),
        captured_at: UNIX_EPOCH,
    }
}

#[cfg(test)]
pub(crate) fn empty_services() -> ServiceReport {
    ServiceReport {
        services: Vec::new(),
        issues: Vec::new(),
        captured_at: UNIX_EPOCH,
    }
}

pub(crate) fn startup() -> StartupReport {
    let entries = (0..36)
        .map(|index| {
            let source = match index % 4 {
                0 => StartupSource::RegistryRun,
                1 => StartupSource::RegistryRunOnce,
                2 => StartupSource::StartupFolder,
                _ => StartupSource::ScheduledTask,
            };
            StartupEntry {
                id: format!("fixture:startup:{index}"),
                name: if index == 0 {
                    "A rather long development tool automatic startup entry".to_owned()
                } else {
                    format!("Startup application {index:02}")
                },
                source,
                scope: if index % 3 == 0 {
                    StartupScope::System
                } else {
                    StartupScope::User
                },
                enabled: index != 1,
                command: (index != 1).then(|| {
                    format!(
                        r#""C:\Program Files\SweepLoom Fixtures\application-{index:02}\helper.exe" --background"#
                    )
                }),
                path: Some(PathBuf::from(format!(
                    r"C:\Program Files\SweepLoom Fixtures\application-{index:02}\helper.exe"
                ))),
                description: (index == 0).then(|| {
                    "A representative entry with a deliberately long path for viewport verification."
                        .to_owned()
                }),
            }
        })
        .collect();
    StartupReport {
        entries,
        issues: Vec::new(),
        captured_at: SystemTime::now(),
    }
}

pub(crate) fn services() -> ServiceReport {
    let services = (0..42)
        .map(|index| {
            let pid = match index {
                0..=2 => 100,
                3 => 200,
                _ if index % 3 == 0 => 0,
                _ => 300 + index,
            };
            ServiceRecord {
                name: if index == 0 {
                    "Dnscache".to_owned()
                } else {
                    format!("FixtureService{index:02}")
                },
                display_name: format!("Windows service example {index:02}"),
                status: match pid {
                    0 => ServiceStatus::Stopped,
                    _ if index == 4 => ServiceStatus::Paused,
                    _ => ServiceStatus::Running,
                },
                start_type: match index % 3 {
                    0 => StartType::Automatic,
                    1 => StartType::Manual,
                    _ => StartType::Disabled,
                },
                pid,
                command: format!(
                    r"C:\Windows\System32\svchost.exe -k FixtureGroup{index:02} --service"
                ),
                account: "LocalSystem".to_owned(),
                dependencies: if index == 0 {
                    vec!["Tcpip".to_owned(), "RpcSs".to_owned()]
                } else {
                    Vec::new()
                },
                description: if index == 0 {
                    "Caches Domain Name System names and responds to local DNS queries.".to_owned()
                } else {
                    format!("Representative service metadata for viewport test {index:02}.")
                },
            }
        })
        .collect();
    ServiceReport {
        services,
        issues: Vec::new(),
        captured_at: SystemTime::now(),
    }
}
