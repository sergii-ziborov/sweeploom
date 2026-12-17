use std::collections::VecDeque;

use sweeploom_hostperf::{GpuAdapter, GpuIssue};

use super::{lines, worst};
use crate::theme::Tone;

const NOW: u64 = 1_800_000_000;
const DAY: u64 = 86_400;

fn with(issue: GpuIssue) -> GpuAdapter {
    GpuAdapter {
        issues: vec![issue],
        ..GpuAdapter::default()
    }
}

fn one(issue: GpuIssue) -> (Tone, String) {
    let l = lines(&with(issue), None, NOW);
    assert_eq!(l.len(), 1);
    (l[0].tone, l[0].text.clone())
}

#[test]
fn a_device_problem_is_bad_and_says_what_windows_says() {
    assert_eq!(
        one(GpuIssue::Problem { code: 43 }),
        (Tone::Warn, "Stopped by Windows (code 43)".to_owned())
    );
    assert_eq!(
        one(GpuIssue::Problem { code: 99 }),
        (Tone::Warn, "Device problem (code 99)".to_owned())
    );
}

#[test]
fn basic_render_only_is_bad() {
    let (tone, text) = one(GpuIssue::BasicRenderOnly);
    assert_eq!(tone, Tone::Warn);
    assert!(text.contains("Basic Render"));
}

#[test]
fn resets_are_a_warning_within_a_week_and_a_note_after() {
    let recent = GpuIssue::Resets {
        count: 2,
        last_unix: NOW - 3 * DAY,
    };
    let (tone, text) = one(recent);
    assert_eq!(tone, Tone::Caution);
    assert_eq!(
        text,
        "Driver reset 2 times in 30 days, the last one 3 days ago"
    );
    let old = GpuIssue::Resets {
        count: 1,
        last_unix: NOW - 8 * DAY,
    };
    let (tone, text) = one(old);
    assert_eq!(tone, Tone::Info);
    assert!(text.starts_with("Driver reset 1 time in 30 days"));
    let unknown = GpuIssue::Resets {
        count: 3,
        last_unix: 0,
    };
    assert_eq!(
        one(unknown),
        (Tone::Info, "Driver reset 3 times in 30 days".to_owned())
    );
}

#[test]
fn full_memory_and_an_old_driver_have_their_tones() {
    let (tone, text) = one(GpuIssue::MemoryNearlyFull {
        used: 31_000_000_000,
        total: 33_812_275_200,
    });
    assert_eq!(tone, Tone::Caution);
    assert!(text.starts_with("Memory nearly full: "), "{text}");
    assert_eq!(
        one(GpuIssue::OldDriver { age_days: 900 }),
        (Tone::Info, "Driver is 2 years old".to_owned())
    );
}

fn load(n: usize, pct: f32) -> VecDeque<f32> {
    VecDeque::from(vec![pct; n])
}

#[test]
fn sustained_load_needs_thirty_samples_at_ninety_percent() {
    let a = GpuAdapter::default();
    let busy = lines(&a, Some(&load(30, 92.0)), NOW);
    assert_eq!(busy.len(), 1);
    assert_eq!(busy[0].tone, Tone::Caution);
    assert_eq!(busy[0].text, "Busy at 92 % over the last 30 readings");
    assert!(lines(&a, Some(&load(30, 85.0)), NOW).is_empty());
    assert!(lines(&a, Some(&load(29, 99.0)), NOW).is_empty());
    assert!(lines(&a, None, NOW).is_empty());
    // Only the newest 30 count: old idle samples do not dilute a busy half minute.
    let mut mixed = load(30, 0.0);
    mixed.extend(load(30, 95.0));
    assert_eq!(lines(&a, Some(&mixed), NOW).len(), 1);
}

#[test]
fn the_worst_line_comes_first_and_decides_the_tone() {
    let a = GpuAdapter {
        issues: vec![
            GpuIssue::OldDriver { age_days: 800 },
            GpuIssue::Problem { code: 43 },
            GpuIssue::MemoryNearlyFull {
                used: 95,
                total: 100,
            },
        ],
        ..GpuAdapter::default()
    };
    let l = lines(&a, None, NOW);
    let tones: Vec<Tone> = l.iter().map(|x| x.tone).collect();
    assert_eq!(tones, [Tone::Warn, Tone::Caution, Tone::Info]);
    assert_eq!(worst(&l), Some(Tone::Warn));
    assert_eq!(worst(&[]), None);
}
