//! What is wrong with one graphics adapter or the NPU, as lines a person reads: a device problem
//! code, only the Basic Render Driver left, driver resets, memory nearly full, an old driver, and
//! sustained load (derived here from the adapter's own line). Pure, so tests cover it.
//!
//! Tones: "bad" is `Tone::Warn`, "warn" is `Tone::Caution`, "info" is `Tone::Info`.

use std::collections::VecDeque;

use sweeploom_hostperf::{GpuAdapter, GpuIssue, problem_text};

use crate::format::format_bytes;
use crate::theme::Tone;

/// Readings that make "busy": the last 30 of the adapter's line. The sampler's pace varies with\n/// the screen and the power mode (1 to 8 s), so the text counts readings, not seconds.
const BUSY_WINDOW: usize = 30;
/// Mean load of the window that counts as sustained, percent.
const BUSY_PCT: f32 = 90.0;
/// A reset this recent is a warning, not a note.
const RECENT_RESET_S: u64 = 7 * 86_400;

/// One problem, ready to show.
#[derive(Clone, Debug, PartialEq)]
pub(crate) struct IssueLine {
    /// How bad it is.
    pub tone: Tone,
    /// A word or two for a narrow cell.
    pub short: String,
    /// The whole sentence.
    pub text: String,
}

fn line(tone: Tone, short: &str, text: String) -> IssueLine {
    IssueLine {
        tone,
        short: short.to_owned(),
        text,
    }
}

/// "3 days ago", "yesterday" or "today".
fn ago(secs: u64) -> String {
    match secs / 86_400 {
        0 => "today".to_owned(),
        1 => "yesterday".to_owned(),
        days => format!("{days} days ago"),
    }
}

fn from_issue(issue: &GpuIssue, now_unix: u64) -> IssueLine {
    match *issue {
        GpuIssue::Problem { code } => {
            let what = problem_text(code);
            let text = if what.starts_with("code") {
                format!("Device problem ({what})")
            } else {
                format!("{what} (code {code})")
            };
            line(Tone::Warn, &format!("Code {code}"), text)
        }
        GpuIssue::BasicRenderOnly => line(
            Tone::Warn,
            "No GPU driver",
            "Only the Microsoft Basic Render Driver is working; no real GPU driver is running"
                .to_owned(),
        ),
        GpuIssue::Resets { count, last_unix } => {
            let times = if count == 1 { "time" } else { "times" };
            let mut text = format!("Driver reset {count} {times} in 30 days");
            let age = now_unix.saturating_sub(last_unix);
            if last_unix > 0 {
                text.push_str(&format!(", the last one {}", ago(age)));
            }
            let tone = if last_unix > 0 && age <= RECENT_RESET_S {
                Tone::Caution
            } else {
                Tone::Info
            };
            line(tone, if count == 1 { "1 reset" } else { "Resets" }, text)
        }
        GpuIssue::MemoryNearlyFull { used, total } => line(
            Tone::Caution,
            "Memory full",
            format!(
                "Memory nearly full: {} of {} in use",
                format_bytes(used),
                format_bytes(total)
            ),
        ),
        GpuIssue::OldDriver { age_days } => line(
            Tone::Info,
            "Old driver",
            format!("Driver is {} years old", (age_days / 365).max(2)),
        ),
    }
}

/// Sustained load from the last 30 samples: needs all 30, and a mean of 90 % or more.
fn busy(load: &VecDeque<f32>) -> Option<IssueLine> {
    if load.len() < BUSY_WINDOW {
        return None;
    }
    let mean = load.iter().rev().take(BUSY_WINDOW).sum::<f32>() / BUSY_WINDOW as f32;
    (mean >= BUSY_PCT).then(|| {
        line(
            Tone::Caution,
            "Busy",
            format!("Busy at {mean:.0} % over the last {BUSY_WINDOW} readings"),
        )
    })
}

/// How loud a tone is; the rest are not problems.
fn rank(tone: Tone) -> u8 {
    match tone {
        Tone::Warn => 3,
        Tone::Caution => 2,
        Tone::Info => 1,
        _ => 0,
    }
}

/// Every problem of `a`, the worst first (stable), with sustained load from `load`.
pub(crate) fn lines(a: &GpuAdapter, load: Option<&VecDeque<f32>>, now_unix: u64) -> Vec<IssueLine> {
    let mut out: Vec<IssueLine> = a.issues.iter().map(|i| from_issue(i, now_unix)).collect();
    out.extend(load.and_then(busy));
    out.sort_by_key(|l| std::cmp::Reverse(rank(l.tone)));
    out
}

/// The loudest tone among `lines`.
pub(crate) fn worst(lines: &[IssueLine]) -> Option<Tone> {
    lines.iter().map(|l| l.tone).max_by_key(|t| rank(*t))
}

#[cfg(test)]
#[path = "gpu_issues_tests.rs"]
mod tests;
