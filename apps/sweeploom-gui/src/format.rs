//! Display helpers shared by every screen.

use std::path::Path;

use sweeploom_core::SafetyAssessment;

#[path = "format_unit.rs"]
mod unit;
pub use unit::{UNIT, format_bytes, format_bytes_bound};
#[cfg(test)]
pub(crate) use unit::{gb, mb};

/// Text of `path` for display: the Windows verbatim prefix is dropped
/// (`\\?\C:\x` shows as `C:\x`, `\\?\UNC\host\share` as `\\host\share`).
/// Display only; the path used for the operation stays as it is.
#[must_use]
pub fn short_path(path: &Path) -> String {
    plain_text(&path.display().to_string())
}

/// [`short_path`] for text that is already a string.
#[must_use]
pub fn plain_text(raw: &str) -> String {
    if let Some(rest) = raw.strip_prefix(r"\\?\UNC\") {
        return format!(r"\\{rest}");
    }
    raw.strip_prefix(r"\\?\").unwrap_or(raw).to_owned()
}

/// `1,204`: digits in groups of three.
#[must_use]
pub fn thousands(value: u64) -> String {
    let digits = value.to_string();
    let mut out = String::with_capacity(digits.len() + digits.len() / 3);
    for (index, digit) in digits.chars().enumerate() {
        if index > 0 && (digits.len() - index).is_multiple_of(3) {
            out.push(',');
        }
        out.push(digit);
    }
    out
}

/// The running line of a walk: `C:\ · 1,234,567 items · 120.4 GB so far · folder`.
#[must_use]
pub fn scan_progress(root: &str, entries: u64, bytes: u64, hint: &str) -> String {
    let mut line = format!(
        "{} · {} items · {} so far",
        plain_text(root.trim()),
        thousands(entries),
        format_bytes(bytes)
    );
    let folder = Path::new(hint)
        .file_name()
        .and_then(|name| name.to_str())
        .unwrap_or(hint);
    if !folder.is_empty() {
        line.push_str(" · ");
        line.push_str(folder);
    }
    line
}

/// Title before the first ` · ` separator.
#[must_use]
pub fn row_caption(title: &str) -> String {
    title.split(" · ").next().unwrap_or(title).to_owned()
}

/// Keep the filename visible when several candidates share a category.
#[must_use]
pub fn candidate_caption(title: &str, path: &Path) -> String {
    let caption = row_caption(title);
    match path.file_name() {
        Some(name) if name.to_string_lossy() != caption => {
            format!("{caption} · {}", name.to_string_lossy())
        }
        _ => caption,
    }
}

/// True when `text` is a global scan/rebuild status that should not occupy a page.
#[must_use]
pub fn is_scan_chatter(text: &str) -> bool {
    let text = text.trim();
    text.ends_with("candidates")
        || text.contains("Folders ready")
        || text.starts_with("Scanning ")
        || text.starts_with("Rebuilding review in the background")
        || text.starts_with("Checking ")
        || text.starts_with("Scan stopped")
        || text.starts_with("Stopping the scan")
        || text.starts_with("Projects found")
        || text.starts_with("Sizing AI stores")
        || text.ends_with("AI store(s) sized")
}

/// "just now", "12 min ago", "3 h ago", "4 d ago" between two unix-ms stamps.
#[must_use]
pub fn ago(now_ms: u64, at_ms: u64) -> String {
    let secs = now_ms.saturating_sub(at_ms) / 1000;
    match secs {
        0..60 => "just now".into(),
        60..3600 => format!("{} min ago", secs / 60),
        3600..86_400 => format!("{} h ago", secs / 3600),
        _ => format!("{} d ago", secs / 86_400),
    }
}

/// sysinfo CPU load. `100` means one logical core, summed across threads.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct CpuLoad {
    /// Cores in use. `750` on the one-core scale is `7.5`.
    pub cores_used: f32,
    /// Share of the whole machine, when the logical core count is known.
    pub machine_percent: Option<f32>,
}

/// Convert a one-core CPU sum into cores and a machine share.
#[must_use]
pub fn cpu_load(one_core_percent: f32, logical_cores: usize) -> CpuLoad {
    let cores_used = one_core_percent.max(0.0) / 100.0;
    let machine_percent = (logical_cores > 0).then(|| cores_used / logical_cores as f32 * 100.0);
    CpuLoad {
        cores_used,
        machine_percent,
    }
}

/// Table and tile text. A known core count becomes a share of the machine.
#[must_use]
pub fn cpu_percent_label(one_core_percent: f32, logical_cores: usize) -> String {
    match cpu_load(one_core_percent, logical_cores).machine_percent {
        Some(machine) => format_machine_percent(machine),
        None => format_cores(one_core_percent.max(0.0) / 100.0),
    }
}

/// "7.5 of 16 cores", or "7.5 cores" before the core count is known.
#[must_use]
pub fn cpu_cores_label(one_core_percent: f32, logical_cores: usize) -> String {
    let used = one_core_percent.max(0.0) / 100.0;
    if logical_cores == 0 {
        format_cores(used)
    } else {
        format!("{used:.1} of {logical_cores} cores")
    }
}

/// Hover explanation for a CPU cell.
#[must_use]
pub fn cpu_hover(one_core_percent: f32, logical_cores: usize) -> String {
    let used = one_core_percent.max(0.0) / 100.0;
    if logical_cores == 0 {
        format!("{used:.1} cores in use. The core count is still settling.")
    } else {
        format!(
            "{used:.1} of {logical_cores} cores. The percent is this row's share of the whole machine."
        )
    }
}

/// True when the row is using a large share of the machine.
#[must_use]
pub fn cpu_is_hot(one_core_percent: f32, logical_cores: usize) -> bool {
    match cpu_load(one_core_percent, logical_cores).machine_percent {
        Some(machine) => machine >= 40.0,
        None => one_core_percent >= 100.0,
    }
}

fn format_machine_percent(value: f32) -> String {
    if value < 0.05 {
        "0%".to_owned()
    } else if value >= 10.0 {
        format!("{value:.0}%")
    } else {
        format!("{value:.1}%")
    }
}

fn format_cores(cores: f32) -> String {
    if cores >= 10.0 {
        format!("{cores:.0} cores")
    } else {
        format!("{cores:.1} cores")
    }
}

/// Home-relative path for compact captions.
#[must_use]
pub fn tilde(path: &Path, home: &Path) -> String {
    let plain = std::path::PathBuf::from(short_path(path));
    let home = std::path::PathBuf::from(short_path(home));
    plain.strip_prefix(&home).map_or_else(
        |_| plain.display().to_string(),
        |rest| format!("~/{}", rest.display()),
    )
}

/// Human safety cell. Avoids Debug truncation.
#[must_use]
pub fn safety_text(assessment: &SafetyAssessment) -> String {
    if assessment.is_blocked() {
        let reason = assessment
            .blockers
            .iter()
            .map(|item| item.label())
            .collect::<Vec<_>>()
            .join(", ");
        if reason.is_empty() {
            "Blocked".to_owned()
        } else {
            format!("Blocked · {reason}")
        }
    } else {
        assessment.level.label().to_owned()
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn downloads_keep_distinct_filenames() {
        let first = Path::new("/Users/example/Downloads/Browser.dmg");
        let second = Path::new("/Users/example/Downloads/Editor.zip");
        assert_eq!(
            candidate_caption(&format!("Downloads · {}", first.display()), first),
            "Downloads · Browser.dmg"
        );
        assert_eq!(
            candidate_caption(&format!("Downloads · {}", second.display()), second),
            "Downloads · Editor.zip"
        );
    }

    #[test]
    fn relative_time_and_home_paths_stay_short() {
        assert_eq!(ago(10_000, 5_000), "just now");
        assert_eq!(ago(3_600_000 * 3 + 5, 5), "3 h ago");
        assert_eq!(
            tilde(Path::new("/Users/a/.codex"), Path::new("/Users/a")),
            "~/.codex"
        );
    }

    #[test]
    fn verbatim_prefixes_are_not_displayed() {
        assert_eq!(plain_text(r"\\?\C:\Users\me\Ollama"), r"C:\Users\me\Ollama");
        assert_eq!(plain_text(r"\\?\UNC\host\share\x"), r"\\host\share\x");
        assert_eq!(plain_text(r"C:\plain"), r"C:\plain");
        assert_eq!(plain_text("/tmp/x"), "/tmp/x");
        assert_eq!(short_path(Path::new("/tmp/x")), "/tmp/x");
        if cfg!(windows) {
            let home = Path::new(r"C:\Users\me");
            let verbatim = Path::new(r"\\?\C:\Users\me\Ollama");
            assert_eq!(tilde(verbatim, home), r"~/Ollama");
            assert_eq!(short_path(verbatim), r"C:\Users\me\Ollama");
        }
    }

    #[test]
    fn cpu_percent_is_a_share_of_the_machine() {
        assert_eq!(cpu_percent_label(750.5, 16), "47%");
        assert_eq!(cpu_percent_label(9.3, 16), "0.6%");
        assert_eq!(cpu_percent_label(750.5, 0), "7.5 cores");
        assert!(cpu_hover(750.5, 16).contains("7.5 of 16 cores"));
        assert!(!cpu_is_hot(9.3, 16));
        assert!(cpu_is_hot(750.5, 16));
    }

    #[test]
    fn thousands_groups_digits_and_the_scan_line_names_the_folder() {
        assert_eq!(thousands(0), "0");
        assert_eq!(thousands(999), "999");
        assert_eq!(thousands(1_204), "1,204");
        assert_eq!(thousands(12_345_678), "12,345,678");
        assert_eq!(
            scan_progress("C:\\", 1_234_567, 120_400_000_000, "Temp"),
            format!(
                "C:\\ · 1,234,567 items · {} so far · Temp",
                format_bytes(120_400_000_000)
            )
        );
    }

    #[test]
    fn inventory_status_is_chatter() {
        assert!(is_scan_chatter("252 candidates"));
        assert!(is_scan_chatter(
            "Folders ready. Building Review in the background…"
        ));
        assert!(!is_scan_chatter("selected 1.2 GB toward 2.0 GB"));
        assert!(!is_scan_chatter("deleted=1 skipped_changed=0 failed=0"));
    }
}
