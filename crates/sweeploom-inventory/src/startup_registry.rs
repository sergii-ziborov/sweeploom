//! HKCU/HKLM Run and RunOnce values. Missing keys are normal.

use super::startup::{StartupEntry, StartupScope, StartupSource, executable_path};

const BASE: &str = r"Software\Microsoft\Windows\CurrentVersion";
const VALUES_MAX: usize = 256;

pub(super) fn read(entries: &mut Vec<StartupEntry>, issues: &mut Vec<String>) {
    let roots = [
        (windows_registry::CURRENT_USER, "HKCU", StartupScope::User),
        (
            windows_registry::LOCAL_MACHINE,
            "HKLM",
            StartupScope::System,
        ),
    ];
    for (root, root_name, scope) in roots {
        for (subkey, source) in [
            ("Run", StartupSource::RegistryRun),
            ("RunOnce", StartupSource::RegistryRunOnce),
        ] {
            let path = format!(r"{BASE}\{subkey}");
            let key = match root.open(&path) {
                Ok(key) => key,
                Err(_) => continue,
            };
            let values = match key.values() {
                Ok(values) => values,
                Err(_) => {
                    issues.push(format!("{root_name}\\{subkey}: values unavailable"));
                    continue;
                }
            };
            for (name, value) in values.take(VALUES_MAX) {
                let Ok(command) = String::try_from(value) else {
                    issues.push(format!("{root_name}\\{subkey}\\{name}: not a text command"));
                    continue;
                };
                entries.push(StartupEntry {
                    id: format!("registry:{root_name}:{subkey}:{name}"),
                    name,
                    source,
                    scope,
                    enabled: true,
                    path: executable_path(&command),
                    command: Some(command),
                    description: Some(format!("Starts from {root_name}\\{subkey}.")),
                });
            }
        }
    }
}
