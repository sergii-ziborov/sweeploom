//! Lockfiles with no source field: NuGet's packages.lock.json and Gradle's
//! gradle.lockfile.
//!
//! Neither file says which feed or repository a package came from, so a name
//! is sent whenever it is a published version. A private feed's package names
//! are not recognised. What can be told apart is not sent: NuGet's own
//! `Project` references and Gradle's `-SNAPSHOT` and range versions.

use serde_json::Value;

use crate::model::{Package, push};

/// packages.lock.json: `dependencies` maps a target framework to its packages.
pub(super) fn nuget(text: &str, out: &mut Vec<Package>, _notes: &mut Vec<String>) -> bool {
    let Ok(doc) = serde_json::from_str::<Value>(text) else {
        return false;
    };
    let Some(frameworks) = doc.get("dependencies").and_then(Value::as_object) else {
        return false;
    };
    for packages in frameworks.values().filter_map(Value::as_object) {
        for (name, item) in packages {
            if item.get("type").and_then(Value::as_str) == Some("Project") {
                continue;
            }
            if let Some(version) = item.get("resolved").and_then(Value::as_str) {
                push(out, name, version, "NuGet", "packages.lock.json");
            }
        }
    }
    true
}

/// gradle.lockfile: `group:artifact:version=configuration,...` lines, with
/// `#` comments and an `empty=` line for configurations with no dependency.
pub(super) fn gradle(text: &str, out: &mut Vec<Package>, _notes: &mut Vec<String>) -> bool {
    let mut complete = true;
    for line in text.lines().map(str::trim) {
        if line.is_empty() || line.starts_with('#') || line.starts_with("empty=") {
            continue;
        }
        let coordinate = line.split('=').next().unwrap_or_default();
        let mut parts = coordinate.split(':');
        let (Some(group), Some(artifact), Some(version), None) =
            (parts.next(), parts.next(), parts.next(), parts.next())
        else {
            complete = false;
            continue;
        };
        if version.ends_with("-SNAPSHOT") || version.contains(['[', '(', ',', '*', '+']) {
            continue;
        }
        push(
            out,
            &format!("{group}:{artifact}"),
            version,
            "Maven",
            "gradle.lockfile",
        );
    }
    complete
}
