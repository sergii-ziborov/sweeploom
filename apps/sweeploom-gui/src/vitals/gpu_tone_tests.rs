use sweeploom_hostperf::{AdapterKind, GpuAdapter, GpuIssue, GpuNow};

use super::{lines, offline_npu_line, tone};
use crate::app::for_tests;
use crate::theme::Tone;
use crate::vitals::kit;

const DAY: u64 = 86_400;

fn gpu_with(issue: GpuIssue) -> GpuNow {
    GpuNow {
        adapters: vec![GpuAdapter {
            kind: AdapterKind::Integrated,
            issues: vec![issue],
            ..GpuAdapter::default()
        }],
        ..GpuNow::default()
    }
}

fn tone_of(issue: GpuIssue) -> Tone {
    let app = for_tests();
    tone(&lines(&app, &gpu_with(issue), false))
}

#[test]
fn an_old_reset_is_a_note_and_leaves_the_tile_plain() {
    let app = for_tests();
    let now = app
        .vitals
        .latest()
        .map_or_else(|| u64::from(kit::now_s()), |n| n.reading.at_ms / 1000);
    let reset = |ago: u64| GpuIssue::Resets {
        count: 1,
        last_unix: now - ago,
    };
    assert_eq!(tone_of(reset(20 * DAY)), Tone::Neutral);
    assert_eq!(
        tone_of(GpuIssue::Resets {
            count: 3,
            last_unix: 0
        }),
        Tone::Neutral
    );
    assert_eq!(tone_of(reset(DAY)), Tone::Caution);
    assert_eq!(tone_of(GpuIssue::Problem { code: 43 }), Tone::Warn);
    assert_eq!(
        tone_of(GpuIssue::OldDriver { age_days: 900 }),
        Tone::Neutral
    );
}

#[test]
fn a_stopped_npu_is_the_npu_tiles_problem_not_the_gpu_tiles() {
    let g = GpuNow {
        offline: vec![GpuAdapter {
            kind: AdapterKind::Npu,
            issues: vec![GpuIssue::Problem { code: 10 }],
            ..GpuAdapter::default()
        }],
        ..GpuNow::default()
    };
    let app = for_tests();
    assert!(lines(&app, &g, false).is_empty());
    assert_eq!(tone(&lines(&app, &g, true)), Tone::Warn);
    let line = offline_npu_line(&app, &g).expect("the stopped NPU has a line");
    assert!(line.text.contains("code 10"), "{}", line.text);
    assert!(offline_npu_line(&app, &gpu_with(GpuIssue::BasicRenderOnly)).is_none());
}
