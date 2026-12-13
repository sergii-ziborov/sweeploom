//! Overview, History, Sessions and the plan controls while the timeline shows
//! a past moment (package R3a).

use std::collections::HashSet;
use std::time::{Duration, SystemTime};

use eframe::egui;
use sweeploom_core::{ProcessKey, SessionId};
use sweeploom_history::HistoryStore;
use sweeploom_rewind::{FakeShape, FakeTimeline};

use super::super::history_board::{HistoryBoard, View};
use super::super::history_rows::Line;
use super::super::{browser_tree_detail, session_members, session_plan};
use super::tiles;
use crate::app::{SweepLoomApp, for_tests};
use crate::sort::Sort;
use crate::widgets::cpu_cores::CoreHistory;

const VITE: u32 = 9200;

fn fake_app() -> (SweepLoomApp, FakeTimeline) {
    let shape = FakeShape {
        procs: 24,
        flows: 10,
        ..FakeShape::default()
    };
    let fake = FakeTimeline::demo(SystemTime::now(), shape);
    let mut app = for_tests();
    crate::rewind::inject_fake(&mut app, &fake);
    (app, fake)
}

fn seek_to(app: &mut SweepLoomApp, fake: &FakeTimeline, secs: u64) {
    crate::rewind::seek(app, fake.ago(secs));
    crate::rewind::frame(app, &egui::Context::default());
}

fn key_of(app: &SweepLoomApp, pid: u32) -> ProcessKey {
    let found = app
        .snapshot
        .as_ref()
        .and_then(|s| s.processes.iter().find(|p| p.pid == pid));
    found.expect("process").key
}

#[test]
fn overview_tiles_show_the_exact_frame_and_the_cores_card_follows_the_series() {
    let (mut app, fake) = fake_app();
    let ctx = egui::Context::default();
    seek_to(&mut app, &fake, 130);
    let shown = app.snapshot.clone().expect("shown");
    assert_eq!(shown.captured_at, fake.ago(130));
    let history = crate::rewind::core_history(&app, &ctx);
    let tail = crate::rewind::tail(&app).expect("tail");
    let want = CoreHistory::from_tail(tail, shown.cpu.split, shown.cpu.physical_cores);
    assert_eq!(history.total, want.total);
    assert_eq!(history.cores, want.cores);
    let cards = tiles::overview_cards(&app, &history);
    let cpu = format!("{:.0}%", shown.cpu.usage_percent);
    let memory = &shown.memory;
    let available = memory
        .available_bytes
        .max(memory.total_bytes.saturating_sub(memory.used_bytes));
    assert_eq!(
        cards[0].0.tile.value,
        crate::format::format_bytes(available)
    );
    assert_eq!(cards[1].0.tile.value, cpu);
    assert!(
        cards
            .iter()
            .any(|(card, _)| card.tile.label == "Disk free · now")
    );
    crate::rewind::resume(&mut app);
    let cards = tiles::overview_cards(&app, &crate::rewind::core_history(&app, &ctx));
    assert!(cards.iter().any(|(card, _)| card.tile.label == "Disk free"));
}

type Tails<'a> = super::super::history_board::Tails<'a>;

fn ensure<'a>(
    board: &mut HistoryBoard,
    app: &'a SweepLoomApp,
    (history, expanded): (&'a HistoryStore, &'a HashSet<String>),
    tails: Option<Tails<'a>>,
) {
    let snapshot = app.snapshot.as_ref().expect("shown");
    board.ensure(&View {
        captured: snapshot.captured_at,
        processes: &snapshot.processes,
        history,
        sessions: &app.sessions,
        sort: Sort::size_desc(),
        expanded,
        tails,
    });
}

/// The item rows of a History board built from the tails of the moment shown,
/// with every group open: pid, cpu, spark and sample count.
fn board_rows(app: &SweepLoomApp) -> Vec<(u32, f32, Vec<f32>, usize)> {
    let tails = |key: ProcessKey| crate::rewind::proc_tail(app, key);
    let history = HistoryStore::default();
    let closed: HashSet<String> = HashSet::new();
    let mut board = HistoryBoard::default();
    ensure(&mut board, app, (&history, &closed), Some(&tails));
    let open: HashSet<String> = board
        .lines
        .iter()
        .filter_map(|line| match line {
            Line::Group { key, .. } => Some(key.clone()),
            Line::Item(_) => None,
        })
        .collect();
    ensure(&mut board, app, (&history, &open), Some(&tails));
    board
        .lines
        .iter()
        .filter_map(|line| match line {
            Line::Item(item) => Some((item.pid, item.cpu, item.spark.clone(), item.samples)),
            Line::Group { .. } => None,
        })
        .collect()
}
#[test]
fn history_rows_equal_the_tails_including_a_process_that_exited_after_t() {
    let (mut app, fake) = fake_app();
    seek_to(&mut app, &fake, 200);
    let shown = app.snapshot.clone().expect("shown");
    assert!(shown.processes.iter().any(|p| p.pid == VITE));
    let rows = board_rows(&app);
    let vite = rows.iter().find(|row| row.0 == VITE).expect("vite row");
    let tail = crate::rewind::proc_tail(&app, key_of(&app, VITE)).expect("tail");
    assert_eq!(vite.1, tail.cpu_now);
    assert_eq!(vite.2, tail.spark, "the spark ends at the moment shown");
    assert_eq!(vite.3, tail.samples as usize);
    assert!(vite.3 > 0, "it has history at that moment");
    let live_now = crate::rewind::live(&app).snapshot.expect("live");
    assert!(
        !live_now.processes.iter().any(|p| p.pid == VITE),
        "and it is gone now"
    );
    assert_eq!(rows.len(), shown.processes.len(), "every process has a row");
}
#[test]
fn the_history_cache_rebuilds_when_the_source_changes_from_rings_to_tails() {
    let (mut app, fake) = fake_app();
    seek_to(&mut app, &fake, 200);
    let history = HistoryStore::default();
    let none: HashSet<String> = HashSet::new();
    let mut board = HistoryBoard::default();
    ensure(&mut board, &app, (&history, &none), None);
    ensure(&mut board, &app, (&history, &none), None);
    let tails = |key: ProcessKey| crate::rewind::proc_tail(&app, key);
    ensure(&mut board, &app, (&history, &none), Some(&tails));
    assert_eq!(board.row_builds, 2, "same sample, new source: rebuilt once");
    ensure(&mut board, &app, (&history, &none), Some(&tails));
    assert_eq!(board.row_builds, 2, "and then cached");
}
#[test]
fn planned_keys_do_not_change_across_live_installs_while_rewound() {
    let (mut app, fake) = fake_app();
    let live_keys: Vec<ProcessKey> = app
        .sessions
        .iter()
        .find(|s| s.processes.iter().any(|k| k.pid == 9500))
        .expect("claude")
        .processes
        .clone();
    app.planned_keys.extend(live_keys.iter().copied());
    seek_to(&mut app, &fake, 200);
    let planned = app.planned_keys.clone();
    let mut sample = crate::rewind::live(&app).snapshot.expect("live").clone();
    for step in 1..=10_u64 {
        sample.captured_at += Duration::from_secs(step);
        let next = sample.clone();
        app.with_live(|app| app.install_snapshot(next));
        assert!(app.rewind.is_rewound(), "the installs never leave the past");
    }
    assert_eq!(app.planned_keys, planned);
}

fn controls_enabled(app: &mut SweepLoomApp) -> bool {
    let ctx = egui::Context::default();
    let mut enabled = true;
    let _ = ctx.run(egui::RawInput::default(), |ctx| {
        egui::CentralPanel::default().show(ctx, |ui| {
            session_plan::controls(app, ui);
            enabled = ui.is_enabled();
        });
    });
    enabled
}

#[test]
fn the_plan_controls_are_disabled_while_rewound_and_back_with_live() {
    let (mut app, fake) = fake_app();
    assert!(controls_enabled(&mut app));
    seek_to(&mut app, &fake, 200);
    assert!(!controls_enabled(&mut app), "plans are made against now");
    crate::rewind::resume(&mut app);
    assert!(controls_enabled(&mut app));
}

fn sessions_frame(app: &mut SweepLoomApp) {
    let ctx = egui::Context::default();
    for _ in 0..2 {
        let _ = ctx.run(egui::RawInput::default(), |ctx| {
            egui::CentralPanel::default().show(ctx, |ui| {
                crate::screens::ui_sessions(app, ui);
            });
        });
    }
}

#[test]
fn a_selected_session_absent_at_t_stays_selected_while_rewound() {
    if crate::edition::STORE {
        return; // The App Store edition has no Sessions screen.
    }
    let (mut app, fake) = fake_app();
    let vite: SessionId = app
        .sessions
        .iter()
        .find(|s| s.processes.iter().any(|k| k.pid == VITE))
        .map(|s| s.id)
        .unwrap_or(SessionId(0));
    // Vite is gone live and not yet running at -6:00: pick it from the past.
    seek_to(&mut app, &fake, 200);
    app.selected_session = Some(vite);
    seek_to(&mut app, &fake, 400);
    app.nav = crate::nav::Nav::Sessions;
    sessions_frame(&mut app);
    assert_eq!(
        app.selected_session,
        Some(vite),
        "the selection survives scrubbing"
    );
    crate::rewind::resume(&mut app);
    sessions_frame(&mut app);
    assert_eq!(
        app.selected_session, None,
        "live clears a selection that is gone"
    );
}

#[test]
fn stop_questions_go_back_to_live_first() {
    let (mut app, fake) = fake_app();
    seek_to(&mut app, &fake, 200);
    session_members::ask(&mut app);
    assert!(!app.rewind.is_rewound() && app.confirm_helpers);
    seek_to(&mut app, &fake, 200);
    browser_tree_detail::ask(&mut app);
    assert!(!app.rewind.is_rewound() && app.browser.confirm_helpers);
}
