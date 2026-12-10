//! Facts the modal prints about a process: role, ages, paths, rates, stop rules.

use std::path::{MAIN_SEPARATOR, Path};
use std::time::Duration;

use sweeploom_browser::{can_stop_helper, process_caption, process_role};
use sweeploom_core::{BrowserPart, ProcessSafetyClass, ProcessSnapshot, browser_identity};

use crate::theme::Tone;

/// Human role of a process.
pub(super) fn role_of(class: ProcessSafetyClass) -> &'static str {
    match class {
        ProcessSafetyClass::SystemCritical => "System critical",
        ProcessSafetyClass::SystemService => "System service",
        ProcessSafetyClass::UserApp => "App",
        ProcessSafetyClass::DeveloperTool => "Developer tool",
        ProcessSafetyClass::DevServer => "Dev server",
        ProcessSafetyClass::Agent => "Agent",
        ProcessSafetyClass::Helper | ProcessSafetyClass::OrphanCandidate => "Helper",
        ProcessSafetyClass::Unknown => "Process",
    }
}

/// Chip tone for a role: dev work stands out, the rest stays quiet.
pub(super) fn role_tone(class: ProcessSafetyClass) -> Tone {
    match class {
        ProcessSafetyClass::DevServer
        | ProcessSafetyClass::Agent
        | ProcessSafetyClass::DeveloperTool => Tone::Info,
        _ => Tone::Muted,
    }
}

/// "Active now" when the process used CPU or disk in the last sample.
pub(super) fn activity_of(process: &ProcessSnapshot) -> (&'static str, Tone) {
    if process.cpu_percent > 0.5 || process.disk_read_delta > 0 || process.disk_write_delta > 0 {
        ("Active now", Tone::Ok)
    } else {
        ("Idle", Tone::Muted)
    }
}

/// "12 s", "5 min", "2 h 14 min", "3 d 4 h".
pub(super) fn age(since: Duration) -> String {
    let secs = since.as_secs();
    match secs {
        0..60 => format!("{secs} s"),
        60..3600 => format!("{} min", secs / 60),
        3600..86_400 => format!("{} h {} min", secs / 3600, (secs % 3600) / 60),
        _ => format!("{} d {} h", secs / 86_400, (secs % 86_400) / 3600),
    }
}

/// Time since the process started, "2 h 14 min ago", when its start is known.
pub(super) fn started_known(process: &ProcessSnapshot) -> Option<String> {
    (process.started_at.is_some() || process.key.started_at_unix_ms != 0)
        .then(|| format!("{} ago", age(process.runtime)))
}

/// Like [`started_known`], with "Unknown" for the rest.
pub(super) fn started_ago(process: &ProcessSnapshot) -> String {
    started_known(process).unwrap_or_else(|| "Unknown".to_owned())
}

/// Path with the home folder as `~`, keeping the OS separator.
pub(super) fn tilde(path: &Path, home: &Path) -> String {
    match path.strip_prefix(home) {
        Ok(rest) if rest.as_os_str().is_empty() => "~".to_owned(),
        Ok(rest) => format!("~{MAIN_SEPARATOR}{}", rest.display()),
        Err(_) => crate::format::short_path(path),
    }
}

/// "812 B/s", "40 KB/s", "1.2 MB/s", "3.4 GB/s".
pub(super) fn rate(bytes_per_second: f64) -> String {
    let value = bytes_per_second.max(0.0);
    let unit = crate::format::UNIT;
    let (giga, mega, kilo) = (unit.giga() as f64, unit.mega() as f64, unit.kilo() as f64);
    if value >= giga {
        format!("{:.1} GB/s", value / giga)
    } else if value >= mega {
        format!("{:.1} MB/s", value / mega)
    } else if value >= kilo {
        format!("{:.0} KB/s", value / kilo)
    } else {
        format!("{value:.0} B/s")
    }
}

/// Byte count that never reads "0 KB" for a few bytes.
pub(super) fn size(bytes: u64) -> String {
    if bytes < crate::format::UNIT.kilo() {
        format!("{bytes} B")
    } else {
        crate::format::format_bytes(bytes)
    }
}

/// The address a browser process was started on, when its command line has one.
pub(crate) fn page_url(command: &[String]) -> Option<String> {
    command.iter().find_map(|part| page_token(part.trim()))
}

fn page_token(value: &str) -> Option<String> {
    let value = value
        .strip_prefix("--url=")
        .or_else(|| value.strip_prefix("--app="))
        .unwrap_or(value);
    let lower = value.to_ascii_lowercase();
    let known = ["https://", "http://", "chrome-extension://"];
    known
        .iter()
        .any(|scheme| lower.starts_with(scheme))
        .then(|| value.to_owned())
}

/// What the Stop button does for one process.
#[derive(Clone, Debug, PartialEq, Eq)]
pub(super) enum StopRule {
    /// Offer a stop; `label` is the button, `ask` the confirmation.
    Stop { label: &'static str, ask: String },
    /// Nothing to offer; the sentence says why.
    Stays(&'static str),
}

/// Stop rules for one process, browser rules included.
pub(super) fn stop_rule(process: &ProcessSnapshot) -> StopRule {
    if process.key.started_at_unix_ms == 0
        || matches!(
            process.safety_class,
            ProcessSafetyClass::SystemCritical | ProcessSafetyClass::SystemService
        )
    {
        return StopRule::Stays("System services stay running.");
    }
    let plain = StopRule::Stop {
        label: "Stop process",
        ask: format!(
            "Stop {} ({})? It can quit without saving.",
            process.name, process.pid
        ),
    };
    let Some(identity) = browser_identity(process) else {
        return plain;
    };
    let role = process_role(&process.command);
    if role == "GPU" {
        return StopRule::Stays("The GPU process stays. Closing it can blank every window.");
    }
    let extension = process
        .command
        .iter()
        .any(|part| part.eq_ignore_ascii_case("--extension-process"));
    if extension || can_stop_helper(role) {
        return StopRule::Stop {
            label: "Close process",
            ask: format!(
                "Close {} ({})? The page it serves may go away.",
                process_caption(&process.command),
                process.pid
            ),
        };
    }
    if identity.part == BrowserPart::Main && role == "Browser" {
        return StopRule::Stop {
            label: "Quit browser",
            ask: format!(
                "Quit {} ({})? This closes the whole browser, not one page.",
                identity.family, process.pid
            ),
        };
    }
    StopRule::Stays(
        "This process stays. Close a Renderer, Content, Utility, or Extension row, or quit the browser itself.",
    )
}

/// Plain text for the Copy details button.
pub(super) fn details_text(process: &ProcessSnapshot, parent: &str) -> String {
    let mut lines = vec![
        format!("{} (pid {})", process.name, process.pid),
        format!("Role: {}", role_of(process.safety_class)),
        format!("Parent: {parent}"),
        format!("Started: {}", started_ago(process)),
        format!("Memory: {}", crate::format::format_bytes(process.rss_bytes)),
    ];
    if let Some(exe) = &process.exe {
        lines.push(format!("Executable: {}", crate::format::short_path(exe)));
    }
    if let Some(cwd) = &process.cwd {
        lines.push(format!("Directory: {}", crate::format::short_path(cwd)));
    }
    if !process.command.is_empty() {
        lines.push(format!("Command: {}", process.command.join(" ")));
    }
    lines.join("\n")
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::time::{Duration, UNIX_EPOCH};
    use sweeploom_core::{NetworkSnapshot, ProcessKey};

    fn process(command: &[&str], class: ProcessSafetyClass) -> ProcessSnapshot {
        ProcessSnapshot {
            key: ProcessKey::new(4, Some(UNIX_EPOCH + Duration::from_secs(30))),
            pid: 4,
            parent: None,
            name: "Google Chrome".into(),
            exe: Some(std::path::PathBuf::from(
                "/Applications/Google Chrome.app/Contents/MacOS/Google Chrome",
            )),
            cwd: None,
            command: command.iter().map(|arg| (*arg).to_owned()).collect(),
            started_at: None,
            runtime: Duration::from_secs(90),
            rss_bytes: 0,
            virtual_bytes: 0,
            cpu_percent: 0.0,
            accumulated_cpu_ms: 0,
            disk_read_delta: 0,
            disk_write_delta: 0,
            network: NetworkSnapshot::default(),
            project: None,
            session: None,
            safety_class: class,
        }
    }

    #[test]
    fn page_url_reads_http_and_extension() {
        let command = [
            "chrome".to_owned(),
            "--url=https://example.com/a".to_owned(),
            "chrome-extension://abcdefghijklmnopabcdefghijklmnop/page.html".to_owned(),
        ];
        assert_eq!(page_url(&command).as_deref(), Some("https://example.com/a"));
        assert!(page_url(&command[2..]).is_some());
        assert!(page_url(&["chrome".into(), "--type=renderer".into()]).is_none());
    }

    #[test]
    fn stop_follows_role() {
        let renderer = process(
            &["Google Chrome Helper", "--type=renderer"],
            ProcessSafetyClass::UserApp,
        );
        assert!(matches!(
            stop_rule(&renderer),
            StopRule::Stop {
                label: "Close process",
                ..
            }
        ));
        let gpu = process(
            &["Google Chrome Helper", "--type=gpu-process"],
            ProcessSafetyClass::UserApp,
        );
        assert!(matches!(stop_rule(&gpu), StopRule::Stays(_)));
        let browser = process(&["Google Chrome"], ProcessSafetyClass::UserApp);
        assert!(matches!(
            stop_rule(&browser),
            StopRule::Stop {
                label: "Quit browser",
                ..
            }
        ));
        let system = process(&["svchost"], ProcessSafetyClass::SystemService);
        assert_eq!(
            stop_rule(&system),
            StopRule::Stays("System services stay running.")
        );
        let mut unknown = renderer;
        unknown.key = ProcessKey::new(4, None);
        assert!(matches!(stop_rule(&unknown), StopRule::Stays(_)));
    }

    #[test]
    fn ages_rates_and_paths_read_plainly() {
        assert_eq!(age(Duration::from_secs(12)), "12 s");
        assert_eq!(age(Duration::from_secs(8040)), "2 h 14 min");
        assert_eq!(rate(812.0), "812 B/s");
        let unit = crate::format::UNIT;
        assert_eq!(rate(40.0 * unit.kilo() as f64), "40 KB/s");
        assert_eq!(rate(1.25 * unit.mega() as f64), "1.2 MB/s");
        assert_eq!(rate(3.0 * unit.giga() as f64), "3.0 GB/s");
        assert_eq!(size(512), "512 B");
        assert_eq!(size(unit.kilo() - 1), format!("{} B", unit.kilo() - 1));
        assert_eq!(size(2 * unit.kilo()), "2 KB");
        let home = Path::new("home").join("me");
        let inside = home.join("code").join("app");
        assert_eq!(
            tilde(&inside, &home),
            format!("~{MAIN_SEPARATOR}code{MAIN_SEPARATOR}app")
        );
        assert_eq!(tilde(&home, &home), "~");
    }
}
