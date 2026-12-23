//! The operation dialog on the fake machine: tokens, refusals, the confirm re-check,
//! runner events, Esc while running, and the log.

use std::time::{Duration, Instant};

use eframe::egui;
use sweeploom_disks::{Block, OpClass, OpEvent, Phase, Rule};

use super::forms::Form;
use super::state::{Run, Stage};
use super::*;
use crate::app::{SweepLoomApp, for_tests};

/// A test app with its own empty app data folder, so log tests do not share a file.
fn app(name: &str) -> SweepLoomApp {
    let mut app = for_tests();
    let dir = std::env::temp_dir()
        .join("sweeploom-ops-tests")
        .join(format!("{name}-{}", std::process::id()));
    let _ = std::fs::remove_dir_all(&dir);
    app.locations.app_data = dir;
    app
}

fn select(app: &SweepLoomApp, letter: char) -> Selection {
    let snap = app.disks.data.snapshot().expect("fake snapshot");
    for disk in &snap.disks {
        for part in &disk.partitions {
            if part
                .volume
                .as_ref()
                .is_some_and(|v| v.letters.contains(&letter))
            {
                return Selection::Partition {
                    disk: disk.id.clone(),
                    extent: part.extent,
                };
            }
        }
    }
    panic!("no {letter}:");
}

fn frame(app: &mut SweepLoomApp, ctx: &egui::Context, input: egui::RawInput) {
    let _ = ctx.run(input, |ctx| show(ctx, app));
}

fn stage(app: &SweepLoomApp) -> Stage {
    app.disks.ops.dialog.as_ref().expect("dialog").stage.clone()
}

fn wait_done(app: &mut SweepLoomApp, ctx: &egui::Context) {
    let start = Instant::now();
    while busy(app) && start.elapsed() < Duration::from_secs(20) {
        poll(app, ctx);
        std::thread::sleep(Duration::from_millis(20));
    }
}

#[test]
fn confirm_waits_for_the_typed_token() {
    let mut app = app("token");
    let e = select(&app, 'E');
    request(&mut app, OpClass::Delete, &e);
    let dialog = app.disks.ops.dialog.as_mut().expect("dialog");
    assert_eq!(dialog.stage, Stage::Form);
    assert!(!dialog.confirmable());
    dialog.token = "D:".into();
    assert!(!dialog.confirmable());
    dialog.token = " e: ".into();
    assert!(dialog.confirmable());
    let plan = dialog.plan.as_ref().expect("plan");
    assert_eq!(plan.token.as_deref(), Some("E:"));
    assert!(plan.erases.is_some());
}

#[test]
fn a_refused_operation_shows_its_checks_and_only_close() {
    let mut app = app("blocked");
    let c = select(&app, 'C');
    request(&mut app, OpClass::Delete, &c);
    let dialog = app.disks.ops.dialog.as_ref().expect("dialog");
    let Stage::Blocked(block) = &dialog.stage else {
        panic!("expected Blocked, got {:?}", dialog.stage);
    };
    assert_eq!(block.rule, Rule::Boot);
    assert!(dialog.checks.iter().any(|c| !c.ok));
    assert!(dialog.closable() && !dialog.confirmable());
    let ctx = egui::Context::default();
    frame(&mut app, &ctx, egui::RawInput::default());
    assert!(is_open(&app));
}

#[test]
fn a_changed_layout_aborts_before_anything_runs() {
    let mut app = app("changed");
    let e = select(&app, 'E');
    request(&mut app, OpClass::Delete, &e);
    let dialog = app.disks.ops.dialog.as_mut().expect("dialog");
    dialog.token = "E:".into();
    if let Ok(plan) = dialog.plan.as_mut() {
        plan.fingerprint = "0000000000000000".into();
    }
    confirm::confirm(&mut app);
    let Stage::Blocked(block) = stage(&app) else {
        panic!("expected Blocked");
    };
    assert_eq!(block.rule, Rule::LayoutChanged);
    assert!(app.disks.ops.dialog.as_ref().unwrap().run.is_none());
    let text = std::fs::read_to_string(log::path(&app.locations.app_data)).unwrap();
    assert!(text.contains("\"event\":\"blocked\""));
    assert!(!text.contains("\"event\":\"requested\""));
}

#[test]
fn a_fake_delete_runs_logs_and_reads_the_layout_again() {
    let mut app = app("delete");
    let ctx = egui::Context::default();
    let e = select(&app, 'E');
    request(&mut app, OpClass::Delete, &e);
    app.disks.ops.dialog.as_mut().unwrap().token = "E:".into();
    confirm::confirm(&mut app);
    assert!(busy(&app));
    wait_done(&mut app, &ctx);
    assert!(matches!(stage(&app), Stage::Done(_)), "{:?}", stage(&app));
    let snap = app.disks.data.snapshot().unwrap();
    let letters: Vec<char> = snap
        .disks
        .iter()
        .flat_map(|d| d.partitions.iter())
        .filter_map(|p| p.volume.as_ref())
        .flat_map(|v| v.letters.clone())
        .collect();
    assert!(!letters.contains(&'E'));
    let text = std::fs::read_to_string(log::path(&app.locations.app_data)).unwrap();
    for event in ["requested", "phase", "done"] {
        assert!(text.contains(&format!("\"event\":\"{event}\"")), "{event}");
    }
    assert!(text.contains("\"op\":\"delete\""));
    assert!(log::unfinished_in(&text).is_none());
    frame(&mut app, &ctx, egui::RawInput::default());
    assert!(is_open(&app));
}

#[test]
fn the_warn_box_names_what_is_erased() {
    let mut app = app("warn");
    let e = select(&app, 'E');
    request(&mut app, OpClass::Delete, &e);
    let dialog = app.disks.ops.dialog.as_ref().expect("dialog");
    let name = dialog::target_name(app.disks.data.snapshot(), dialog);
    assert_eq!(name, "E: (Old backup)");
    let text = parts::warn_text(&name, 312 << 30);
    assert!(text.starts_with("Everything on E: (Old backup) is erased: "));
    assert!(text.ends_with("This cannot be undone."));
}

fn running(app: &mut SweepLoomApp, cancellable: bool) {
    let e = select(app, 'E');
    request(app, OpClass::Delete, &e);
    let dialog = app.disks.ops.dialog.as_mut().unwrap();
    dialog.stage = Stage::Running;
    let mut run = Run::new("0123456789abcdef0123456789abcdef".into(), None, cancellable);
    run.phase = Some(Phase::Run);
    dialog.run = Some(run);
}

fn escape() -> egui::RawInput {
    egui::RawInput {
        events: vec![egui::Event::Key {
            key: egui::Key::Escape,
            physical_key: None,
            pressed: true,
            repeat: false,
            modifiers: egui::Modifiers::NONE,
        }],
        ..Default::default()
    }
}

#[test]
fn escape_is_ignored_while_an_operation_runs() {
    let mut app = app("escape");
    let ctx = egui::Context::default();
    running(&mut app, false);
    frame(&mut app, &ctx, egui::RawInput::default());
    frame(&mut app, &ctx, escape());
    assert!(is_open(&app) && busy(&app));
    confirm::apply(&mut app, OpEvent::Lost("The helper stopped.".into()));
    assert!(matches!(
        stage(&app),
        Stage::Failed {
            after_run: true,
            ..
        }
    ));
    frame(&mut app, &ctx, escape());
    frame(&mut app, &ctx, egui::RawInput::default());
    assert!(!is_open(&app));
}

#[test]
fn declined_and_lost_say_what_happened() {
    let mut app = app("declined");
    running(&mut app, true);
    confirm::apply(&mut app, OpEvent::Declined);
    assert_eq!(stage(&app), Stage::Declined);
    let (text, _) = progress::result_text(&Stage::Declined).unwrap();
    assert_eq!(text, "Nothing changed. Windows permission was not given.");
    let failed = Stage::Failed {
        text: "Access denied.".into(),
        after_run: true,
    };
    let (text, _) = progress::result_text(&failed).unwrap();
    assert!(text.ends_with("The layout may have changed; it was read again."));
    running(&mut app, true);
    confirm::apply(
        &mut app,
        OpEvent::Blocked(Block {
            rule: Rule::InUse,
            text: "Close programs using E:, then try again.".into(),
        }),
    );
    assert!(matches!(stage(&app), Stage::Blocked(_)));
    assert!(!busy(&app));
}

#[test]
fn an_operation_without_a_result_shows_a_notice_once() {
    let mut app = app("notice");
    let dir = app.locations.app_data.clone();
    let id = "0123456789abcdef0123456789abcdef";
    log::append(&dir, id, "requested", serde_json::json!({"op": "delete"}));
    log::event(&dir, id, &OpEvent::Phase(Phase::Run));
    let ctx = egui::Context::default();
    poll(&mut app, &ctx);
    assert_eq!(notice(&app).as_deref(), Some(log::UNFINISHED));
    dismiss_notice(&mut app);
    assert!(notice(&app).is_none());
    let mut again = super::super::DisksScreen::for_tests();
    std::mem::swap(&mut app.disks, &mut again);
    poll(&mut app, &ctx);
    assert!(notice(&app).is_none());
}

#[test]
fn the_log_rotates_at_one_mib() {
    let app = app("rotate");
    let dir = &app.locations.app_data;
    std::fs::create_dir_all(dir).unwrap();
    std::fs::write(log::path(dir), vec![b'x'; log::MAX_BYTES as usize]).unwrap();
    log::seen(dir, "a");
    assert!(dir.join(log::ROTATED).exists());
    let text = std::fs::read_to_string(log::path(dir)).unwrap();
    assert_eq!(text.lines().count(), 1);
}

#[test]
fn whole_disk_clone_offers_a_destination_and_finishes_a_fake_run() {
    let mut app = app("clone");
    let ctx = egui::Context::default();
    let snapshot = app.disks.data.snapshot().unwrap();
    let source = snapshot.disks[0].clone();
    let destination = snapshot.disks[1].clone();
    let actions = crate::disks::drives::actions_for(&sweeploom_disks::Spot::Disk(&source));
    assert_eq!(actions.len(), 1);
    assert_eq!(actions[0].label, "Clone disk…");
    assert_eq!(actions[0].classes, &[OpClass::Clone]);
    assert!(actions[0].danger);

    let selection = Selection::Disk(source.id.clone());
    request(&mut app, OpClass::Clone, &selection);
    let dialog = app.disks.ops.dialog.as_mut().unwrap();
    let Form::Clone {
        destination: selected,
        destinations,
    } = &dialog.form
    else {
        panic!("expected the clone form");
    };
    assert_eq!(selected, &Some(destination.id.clone()));
    assert_eq!(destinations, &vec![destination.clone()]);
    assert_eq!(dialog::confirm_text(&dialog.form), "Clone");
    let plan = dialog.plan.as_ref().unwrap();
    assert_eq!(plan.token.as_deref(), Some("DISK 1"));
    let warning_name = dialog::target_name(app.disks.data.snapshot(), dialog);
    assert!(warning_name.contains("Disk 1"));
    assert!(warning_name.contains(&destination.model));
    dialog.token = "DISK 1".into();
    assert!(dialog.confirmable());

    frame(
        &mut app,
        &ctx,
        egui::RawInput {
            screen_rect: Some(egui::Rect::from_min_size(
                egui::Pos2::ZERO,
                egui::vec2(480.0, 640.0),
            )),
            ..Default::default()
        },
    );
    confirm::confirm(&mut app);
    wait_done(&mut app, &ctx);
    assert!(matches!(stage(&app), Stage::Done(_)), "{:?}", stage(&app));
    let after = app.disks.data.snapshot().unwrap();
    assert_eq!(after.disks[1].id, destination.id);
    assert_eq!(after.disks[1].size, destination.size);
    assert_eq!(after.disks[1].partitions, source.partitions);
    let text = std::fs::read_to_string(log::path(&app.locations.app_data)).unwrap();
    assert!(text.contains("\"op\":\"clone\""));
}

#[test]
fn analyze_opens_without_a_token_and_shots_can_inject() {
    let mut app = app("analyze");
    let disk = app.disks.data.snapshot().unwrap().disks[1].id.clone();
    analyze(&mut app, &disk);
    let dialog = app.disks.ops.dialog.as_ref().expect("dialog");
    assert!(dialog.confirmable(), "{:?}", dialog.plan);
    let e = select(&app, 'E');
    inject(
        &mut app,
        Inject::Dialog {
            class: OpClass::Format,
            selection: e,
            token: "E:".into(),
        },
    );
    assert!(app.disks.ops.dialog.as_ref().unwrap().confirmable());
    inject(&mut app, Inject::Running(Phase::Run));
    assert!(busy(&app));
    inject(&mut app, Inject::Done);
    assert!(matches!(stage(&app), Stage::Done(_)));
}
