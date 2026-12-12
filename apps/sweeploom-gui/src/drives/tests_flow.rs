//! Tests of every action the page can take. All of it runs on fake drives: no device, no explorer
//! window, no startup entry, no real vault.

use eframe::egui;

use super::fake::{self, Scene};
use super::ui_editor::AddDrive;
use super::ui_jobs::{add_drive, apply};
use super::ui_report::Confirm;
use super::ui_tab::{Act, Dialog};
use super::worker::{Added, Msg, VolumeChoice};
use super::{DriveId, Drives, flow};
use crate::app::{SweepLoomApp, for_layout_tests};
use crate::nav::Nav;
use crate::top_tabs::{SettingsView, VaultView};

pub(super) fn app() -> SweepLoomApp {
    let mut app = for_layout_tests();
    app.drives.inject_shot_fake(Scene::Running);
    // Nothing here may read the saved vault folder pointer of the real user.
    app.drives.vault_file = Box::new(|| None);
    app
}

pub(super) fn run(app: &mut SweepLoomApp, acts: Vec<Act>) {
    apply(app, &egui::Context::default(), acts);
}

pub(super) fn id(text: &str) -> DriveId {
    DriveId(text.to_owned())
}

pub(super) fn toast(drives: &Drives) -> String {
    drives
        .ui
        .toast
        .as_ref()
        .map(|t| t.text.clone())
        .unwrap_or_default()
}

pub(super) fn drive_of(app: &SweepLoomApp, drive: &str) -> sweeploom_drivesync::DriveConfig {
    app.drives.drive(drive).cloned().expect("a fake drive")
}

#[test]
fn page_actions_change_the_settings_of_a_drive() {
    let mut app = app();
    run(
        &mut app,
        vec![
            Act::SetAuto(id("d-backup"), false),
            Act::SetLock(id("d-backup"), true),
            Act::SetLockVault(id("d-backup"), false),
        ],
    );
    let backup = drive_of(&app, "d-backup");
    assert!(!backup.auto_start && backup.lock_on_removal && !backup.lock_vault_on_removal);
    run(
        &mut app,
        vec![
            Act::Rename(id("d-backup"), "Daily".into()),
            Act::JobOn(id("d-backup"), "j-work".into(), false),
        ],
    );
    let backup = drive_of(&app, "d-backup");
    assert_eq!(backup.name, "Daily");
    assert!(!backup.jobs[0].enabled && backup.jobs[1].enabled);
    run(&mut app, vec![Act::Select(id("d-key"))]);
    assert_eq!(app.drives.ui.selected, Some(id("d-key")));
}

#[test]
fn saving_a_job_adds_or_replaces_and_removing_asks_first() {
    let mut app = app();
    let mut job = drive_of(&app, "d-backup").jobs[0].clone();
    job.name = "Work files".into();
    run(
        &mut app,
        vec![Act::SaveJob(id("d-backup"), Box::new(job.clone()))],
    );
    let backup = drive_of(&app, "d-backup");
    assert_eq!(
        (backup.jobs.len(), backup.jobs[0].name.as_str()),
        (3, "Work files")
    );
    job.id = "j-new".into();
    job.target = "New".into();
    run(&mut app, vec![Act::SaveJob(id("d-backup"), Box::new(job))]);
    assert_eq!(drive_of(&app, "d-backup").jobs.len(), 4);
    run(
        &mut app,
        vec![Act::AskRemoveJob(id("d-backup"), "j-new".into())],
    );
    let Some(Dialog::Confirm(confirm)) = &app.drives.ui.dialog else {
        panic!("a question first");
    };
    let (title, _, button) = confirm.texts();
    assert_eq!((title.as_str(), button), ("Remove Work files?", "Remove"));
    assert_eq!(
        drive_of(&app, "d-backup").jobs.len(),
        4,
        "nothing is removed before the answer"
    );
    let Some(Dialog::Confirm(confirm)) = app.drives.ui.dialog.take() else {
        panic!();
    };
    let Act::RemoveJob(drive, job) = confirm.act() else {
        panic!("yes removes the job");
    };
    run(&mut app, vec![Act::RemoveJob(drive, job)]);
    assert_eq!(drive_of(&app, "d-backup").jobs.len(), 3);
}

#[test]
fn forgetting_a_drive_removes_its_settings_and_its_memory_only() {
    let mut app = app();
    run(&mut app, vec![Act::AskForget(id("d-key"))]);
    let Some(Dialog::Confirm(confirm)) = app.drives.ui.dialog.take() else {
        panic!("a question first");
    };
    assert_eq!(confirm.texts().2, "Forget drive");
    assert!(confirm.texts().1.contains("not touched"));
    assert_eq!(
        confirm,
        Confirm::forget(id("d-key"), "KEY".into(), String::new())
    );
    run(&mut app, vec![confirm.act()]);
    assert!(app.drives.drive("d-key").is_none() && app.drives.drive("d-backup").is_some());
    run(&mut app, vec![Act::AskClean(id("d-backup"))]);
    let Some(Dialog::Confirm(confirm)) = app.drives.ui.dialog.take() else {
        panic!("a question first");
    };
    assert_eq!(confirm.texts().2, "Clean archive");
}

#[test]
fn reports_open_for_a_drive_with_runs_and_say_so_when_there_are_none() {
    let mut app = app();
    run(&mut app, vec![Act::Report(id("d-key"), None)]);
    assert_eq!(toast(&app.drives), "There is no report yet.");
    run(&mut app, vec![Act::Report(id("d-archive"), None)]);
    let Some(Dialog::Report(report)) = &app.drives.ui.dialog else {
        panic!("the report opens");
    };
    assert_eq!(report.errors().len(), 2);
    run(
        &mut app,
        vec![Act::Report(id("d-backup"), Some("nope".into()))],
    );
    assert!(
        matches!(app.drives.ui.dialog, Some(Dialog::Report(_))),
        "an unknown folder keeps the old dialog"
    );
}

#[test]
fn the_page_opens_settings_and_the_vault_through_deep_links() {
    let mut app = app();
    run(&mut app, vec![Act::Settings]);
    assert_eq!(
        (app.nav, app.settings_view),
        (Nav::Settings, SettingsView::DriveSync)
    );
    run(&mut app, vec![Act::UnlockVault]);
    assert_eq!((app.nav, app.vault_view), (Nav::Vault, VaultView::Items));
}

#[test]
fn nothing_opens_a_window_for_a_drive_that_is_not_connected() {
    let mut app = app();
    run(
        &mut app,
        vec![
            Act::OpenOnDrive(id("d-archive")),
            Act::Clean(id("d-archive")),
            Act::Sync(id("d-archive")),
        ],
    );
    assert!(!app.drives.worker.is_busy() && !app.drives.worker.queued("d-archive"));
    assert!(toast(&app.drives).contains("Connect Archive-2TB first"));
    run(&mut app, vec![Act::OpenOnDrive(id("d-archive"))]);
    assert_eq!(toast(&app.drives), "The drive is not connected.");
}

pub(super) fn added() -> Added {
    let config = fake::config().drives.remove(1);
    Added {
        config,
        guid: "\\\\?\\Volume{new}\\".to_owned(),
        free: 7,
    }
}

#[test]
fn an_added_drive_is_saved_selected_and_remembered_on_this_pc() {
    let mut app = app();
    let ctx = egui::Context::default();
    let mut new = added();
    new.config.id = "d-new".to_owned();
    new.config.name = "Fresh".to_owned();
    flow::on_msg(
        &mut app.drives,
        &ctx,
        Msg::Added(Ok(Added {
            config: new.config.clone(),
            guid: new.guid.clone(),
            free: 7,
        })),
    );
    assert!(app.drives.drive("d-new").is_some());
    assert_eq!(app.drives.guids.get("d-new"), Some(&new.guid));
    assert_eq!(app.drives.ui.selected, Some(id("d-new")));
    assert_eq!(app.drives.ui.free.get("d-new"), Some(&7));
    assert_eq!(toast(&app.drives), "Added Fresh.");
    flow::on_msg(
        &mut app.drives,
        &ctx,
        Msg::Added(Err("The drive could not be read.".into())),
    );
    assert_eq!(toast(&app.drives), "The drive could not be read.");
}

#[test]
fn at_most_sixteen_drives_can_be_added() {
    let mut drives = Drives::inert();
    for n in 0..16 {
        let mut one = added();
        one.config.id = format!("d-{n}");
        add_drive(&mut drives, one);
    }
    assert_eq!(drives.cfg.drives.len(), 16);
    add_drive(&mut drives, added());
    assert_eq!(drives.cfg.drives.len(), 16);
    assert!(toast(&drives).contains("At most 16"));
}

#[test]
fn picking_a_volume_asks_before_adding_it() {
    let mut app = app();
    let volume = VolumeChoice {
        guid: "g".into(),
        label: "STICK".into(),
        letter: Some('G'),
        fs: "exFAT".into(),
        total: 1 << 30,
        free: 1 << 29,
        bitlocker: sweeploom_disks::BitLocker::Off,
        removable: true,
    };
    assert!(
        volume
            .menu_text()
            .starts_with("STICK \u{b7} G: \u{b7} exFAT"),
        "{}",
        volume.menu_text()
    );
    run(&mut app, vec![Act::PickVolume(volume)]);
    let Some(Dialog::Add(add)) = &mut app.drives.ui.dialog else {
        panic!("the confirmation opens");
    };
    assert!(!add.key_only);
    let AddDrive { volume, .. } = &**add;
    assert_eq!(volume.label, "STICK");
}
