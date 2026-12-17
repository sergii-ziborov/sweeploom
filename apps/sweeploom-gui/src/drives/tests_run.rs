//! Tests of what the worker's answers do to the page: reports, held plans, previews, volumes.

use std::time::{Duration, SystemTime};

use eframe::egui;
use sweeploom_drivesync::{Outcome, Progress, RelPath, ReviewReason, RunReport, Totals};

use super::config_io::Status;
use super::fake::{self};
use super::tests_flow::{app, drive_of, id, run, toast};
use super::ui_tab::{Act, Dialog};
use super::worker::Msg;
use super::{Drives, dialog_open, flow};

pub(super) fn report(job: &str, outcome: Outcome, errors: Vec<(RelPath, String)>) -> RunReport {
    RunReport {
        job: job.to_owned(),
        started: SystemTime::now() - Duration::from_secs(60),
        finished: SystemTime::now(),
        outcome,
        totals: Totals {
            copy_files: 5,
            copy_bytes: 500,
            update_files: 1,
            update_bytes: 100,
            ..Totals::default()
        },
        archived: 2,
        errors,
        archive_dir: Some("E:\\.sweeploom-sync\\archive\\2026-12-10_140212".into()),
    }
}

#[test]
fn a_finished_run_is_kept_logged_and_flags_the_drive() {
    let mut drives = Drives::inert();
    drives.cfg = fake::config();
    let ctx = egui::Context::default();
    let done = |drives: &mut Drives, r: RunReport| {
        flow::on_msg(
            drives,
            &ctx,
            Msg::Done {
                drive: "d-backup".into(),
                report: r,
            },
        );
    };
    done(&mut drives, report("j-work", Outcome::Done, Vec::new()));
    let kept = &drives.ui.last["d-backup"];
    assert_eq!(
        (
            kept[0].status,
            kept[0].files,
            kept[0].bytes,
            kept[0].archived
        ),
        (Status::Done, 6, 600, 2)
    );
    assert_eq!(kept[0].name, "Work");
    assert_eq!(drives.notes["d-backup"], super::Note::default());
    let errors = vec![(RelPath("a/b.txt".into()), "Access is denied.".to_owned())];
    done(
        &mut drives,
        report("j-work", Outcome::DoneWithErrors, errors),
    );
    assert_eq!(drives.ui.last["d-backup"].len(), 1, "one report per folder");
    assert_eq!(drives.ui.last["d-backup"][0].errors[0].0, "a/b.txt");
    done(
        &mut drives,
        report(
            "j-pics",
            Outcome::NeedsReview(ReviewReason::EmptySource),
            Vec::new(),
        ),
    );
    assert_eq!(
        drives.notes["d-backup"].review,
        Some(ReviewReason::EmptySource)
    );
    done(
        &mut drives,
        report("j-pics", Outcome::DriveRemoved, Vec::new()),
    );
    assert!(
        drives.notes["d-backup"]
            .failed
            .as_deref()
            .unwrap()
            .contains("removed")
    );
    assert_eq!(drives.ui.last["d-backup"].len(), 2);
}

#[test]
fn a_vault_backup_made_while_locked_is_flagged_unverified() {
    let mut drives = Drives::inert();
    drives.cfg = fake::config();
    let ctx = egui::Context::default();
    drives
        .unverified
        .store(true, std::sync::atomic::Ordering::SeqCst);
    let msg = |job: &str| Msg::Done {
        drive: "d-backup".into(),
        report: report(job, Outcome::Done, Vec::new()),
    };
    flow::on_msg(&mut drives, &ctx, msg("j-work"));
    assert!(
        !drives.notes["d-backup"].unverified,
        "a folder job never sets it"
    );
    flow::on_msg(&mut drives, &ctx, msg("j-vault"));
    assert!(drives.notes["d-backup"].unverified);
    flow::on_msg(&mut drives, &ctx, msg("j-vault"));
    assert!(
        !drives.notes["d-backup"].unverified,
        "the flag was consumed; the next run is verified"
    );
}

#[test]
fn a_held_plan_waits_and_run_anyway_queues_the_approved_sync() {
    let mut app = app();
    app.drives
        .guids
        .insert("d-backup".into(), "\\\\?\\Volume{b}\\".into());
    let ctx = egui::Context::default();
    let job = drive_of(&app, "d-backup").jobs[1].clone();
    let plan = fake::plan(
        4,
        Some(ReviewReason::ManyDeletes {
            files: 412,
            pct: 38,
        }),
    );
    flow::on_msg(
        &mut app.drives,
        &ctx,
        Msg::Held {
            drive: "d-backup".into(),
            job: job.clone(),
            plan,
        },
    );
    assert_eq!(
        app.drives.notes["d-backup"].review,
        Some(ReviewReason::ManyDeletes {
            files: 412,
            pct: 38
        })
    );
    run(
        &mut app,
        vec![Act::PreviewJob(id("d-backup"), String::new())],
    );
    let Some(Dialog::Preview(preview)) = &app.drives.ui.dialog else {
        panic!("the preview opens");
    };
    assert!(preview.plan().is_some(), "a held plan shows at once");
    let plan = preview.plan().cloned().unwrap();
    run(
        &mut app,
        vec![Act::RunPlan(id("d-backup"), job, Box::new(plan))],
    );
    assert!(app.drives.worker.queued("d-backup"));
    assert!(
        app.drives.notes["d-backup"].review.is_none() && !app.drives.held.contains_key("d-backup")
    );
}

#[test]
fn a_preview_of_a_drive_that_cannot_be_planned_says_why() {
    let mut app = app();
    run(
        &mut app,
        vec![Act::PreviewJob(id("d-archive"), "j-arch".into())],
    );
    assert_eq!(toast(&app.drives), "Connect Archive-2TB first.");
    run(
        &mut app,
        vec![Act::PreviewJob(id("d-backup"), String::new())],
    );
    assert!(toast(&app.drives).contains("not recognized"));
    assert!(!dialog_open(&app));
    app.drives.guids.insert("d-backup".into(), "g".into());
    run(
        &mut app,
        vec![Act::PreviewJob(id("d-backup"), "j-work".into())],
    );
    let Some(Dialog::Preview(preview)) = &mut app.drives.ui.dialog else {
        panic!("the preview opens");
    };
    assert!(
        preview.plan().is_none() && preview.is("d-backup", "j-work"),
        "it waits for the worker"
    );
    let ctx = egui::Context::default();
    flow::on_msg(
        &mut app.drives,
        &ctx,
        Msg::Preview {
            drive: "d-backup".into(),
            job: "j-work".into(),
            result: Ok(fake::plan(2, None)),
        },
    );
    let Some(Dialog::Preview(preview)) = &app.drives.ui.dialog else {
        panic!("still open");
    };
    assert!(preview.plan().is_some());
}

#[test]
fn the_empty_add_menu_says_when_the_connected_drive_is_already_added() {
    use super::ui_tab::empty_menu_text;
    assert_eq!(empty_menu_text(false), "No other drive is connected.");
    assert_eq!(
        empty_menu_text(true),
        "No other drive can be added. Connected drives are already added or cannot be used."
    );
}

#[test]
fn only_the_guids_of_configured_drives_hide_a_volume_from_the_add_menu() {
    let mut app = app();
    app.drives
        .guids
        .insert("d-backup".into(), "\\\\?\\Volume{b}\\".into());
    app.drives
        .guids
        .insert("d-gone".into(), "\\\\?\\Volume{stale}\\".into());
    assert!(!app.drives.cfg.drives.iter().any(|d| d.id == "d-gone"));
    assert_eq!(
        super::ui_state::taken_guids(&app.drives),
        vec!["\\\\?\\Volume{b}\\".to_owned()],
        "a leftover guid of a drive that is no longer configured is not taken"
    );
}

#[test]
fn the_worker_messages_for_volumes_and_cleaning_update_the_page() {
    let mut app = app();
    let ctx = egui::Context::default();
    flow::on_msg(
        &mut app.drives,
        &ctx,
        Msg::Volumes(Err("The disks could not be read.".into())),
    );
    assert!(matches!(
        app.drives.ui.volumes,
        super::ui_tab::VolumeList::Failed(_)
    ));
    flow::on_msg(&mut app.drives, &ctx, Msg::Volumes(Ok(Vec::new())));
    assert!(
        matches!(&app.drives.ui.volumes, super::ui_tab::VolumeList::Ready(list) if list.is_empty())
    );
    flow::on_msg(
        &mut app.drives,
        &ctx,
        Msg::Cleaned {
            drive: "d-backup".into(),
            result: Ok(3),
        },
    );
    assert_eq!(toast(&app.drives), "Removed 3 old archive folders.");
    flow::on_msg(
        &mut app.drives,
        &ctx,
        Msg::Cleaned {
            drive: "d-backup".into(),
            result: Ok(0),
        },
    );
    assert!(toast(&app.drives).contains("nothing old"));
    flow::on_msg(
        &mut app.drives,
        &ctx,
        Msg::Progress {
            drive: "d".into(),
            job: "j".into(),
            progress: Progress {
                files_done: 1,
                files_total: 2,
                bytes_done: 1,
                bytes_total: 2,
                current: None,
            },
        },
    );
}
