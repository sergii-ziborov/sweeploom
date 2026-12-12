//! Tests of the job editor, the preview, the report sentences and the job lines.

use sweeploom_drivesync::{ConflictRule, Mode, ReviewReason, Source};

use super::config_io::Status;
use super::fake::{self};
use super::ui_editor::Editor;
use super::ui_jobs::{job_sub, mode_text};
use super::ui_preview::{Chip, Preview, describe, kind_of, shown, summary};
use super::ui_report::{status_sentence, status_tone};
use crate::theme::Tone;

#[test]
fn a_new_folder_job_needs_an_existing_folder_a_valid_target_and_a_name() {
    let backup = fake::config().drives.remove(0);
    let mut ed = Editor::new(&backup, None, false);
    assert_eq!(ed.problems().source.as_deref(), Some("Choose a folder."));
    assert!(!ed.can_save());
    ed.folder = "Z:\\definitely\\not\\here".to_owned();
    assert_eq!(
        ed.problems().source.as_deref(),
        Some("This folder does not exist.")
    );
    let here = std::env::temp_dir();
    ed.picked(&here);
    assert!(ed.problems().none(), "{:?}", ed.problems());
    assert!(
        ed.can_save(),
        "the folder name fills in the title and the target"
    );
    assert!(!ed.name.is_empty() && !ed.target.is_empty());
    ed.target = "work\\raw".to_owned();
    let clash = ed.problems().target.unwrap();
    assert!(clash.contains("already uses Work"), "{clash}");
    ed.target = "CON".to_owned();
    assert!(ed.problems().target.is_some());
    ed.target = "Fine".to_owned();
    ed.name = "  ".to_owned();
    assert!(!ed.can_save(), "a name is needed");
}

#[test]
fn the_job_built_from_the_editor_is_trimmed_and_mirror_forces_versions() {
    let backup = fake::config().drives.remove(0);
    let mut ed = Editor::new(&backup, None, false);
    ed.fill_for_shot(" C:\\Users\\demo\\Pictures ");
    ed.excludes = "  *.tmp \n\n Thumbs.db\n".to_owned();
    ed.mode = Mode::Mirror;
    ed.keep = false;
    ed.conflict = ConflictRule::Skip;
    let job = ed.to_job();
    assert_eq!(
        job.source,
        Source::Folder("C:\\Users\\demo\\Pictures".into())
    );
    assert_eq!(job.excludes, ["*.tmp", "Thumbs.db"]);
    assert!(job.keep_versions && job.enabled && !job.cloud_files);
    assert_eq!((job.mode, job.conflict), (Mode::Mirror, ConflictRule::Skip));
    assert!(job.id.starts_with("j-") && job.id.len() == 10);
    assert_eq!(
        Editor::new(&backup, None, false).to_job().excludes.len(),
        5,
        "the default excludes"
    );
}

#[test]
fn editing_a_job_keeps_its_id_and_may_keep_its_own_target() {
    let backup = fake::config().drives.remove(0);
    let work = backup.jobs[0].clone();
    let mut ed = Editor::new(&backup, Some(work.clone()), false);
    ed.fill_for_shot("C:\\Users\\demo\\Documents\\Work");
    assert!(ed.problems().none(), "{:?}", ed.problems());
    let saved = ed.to_job();
    assert_eq!(
        (saved.id.as_str(), saved.target.as_str()),
        ("j-work", "Work")
    );
    assert_eq!(saved.mode, work.mode);
}

#[test]
fn a_vault_job_has_no_folder_and_is_never_mirrored() {
    let mut backup = fake::config().drives.remove(0);
    let mut ed = Editor::new(&backup, None, false);
    ed.vault = true;
    assert_eq!(
        ed.problems().source.as_deref(),
        Some("This drive already has a vault job.")
    );
    backup.jobs.retain(|j| j.source != Source::Vault);
    let mut ed = Editor::new(&backup, None, false);
    ed.vault = true;
    ed.mode = Mode::Mirror;
    ed.name = "Vault".to_owned();
    assert!(ed.can_save());
    let job = ed.to_job();
    assert_eq!((job.id.as_str(), job.target.as_str()), ("j-vault", ""));
    assert_eq!((job.source, job.mode), (Source::Vault, Mode::Copy));
    assert!(job.verify && job.keep_versions && job.conflict == ConflictRule::SourceWins);
}

#[test]
fn the_first_job_warning_blocks_saving_until_it_is_understood() {
    let key = fake::config().drives.remove(1);
    let mut ed = Editor::new(&key, None, true);
    ed.fill_for_shot("C:\\Users\\demo\\Docs");
    assert!(!ed.can_save());
    ed.understood = true;
    assert!(ed.can_save());
}

#[test]
fn too_many_exclude_patterns_are_refused() {
    let backup = fake::config().drives.remove(0);
    let mut ed = Editor::new(&backup, None, false);
    ed.fill_for_shot("C:\\x");
    ed.excludes = (0..65)
        .map(|n| format!("p{n}"))
        .collect::<Vec<_>>()
        .join("\n");
    assert!(ed.problems().excludes.is_some() && !ed.can_save());
}

#[test]
fn preview_filters_describe_and_summarize_a_plan() {
    let plan = fake::plan(10, Some(ReviewReason::FirstMirror));
    assert_eq!(shown(&plan, Chip::All).len(), plan.actions.len());
    assert_eq!(shown(&plan, Chip::Copy).len(), 10);
    assert_eq!(shown(&plan, Chip::Delete).len(), 3);
    assert_eq!(shown(&plan, Chip::Conflict).len(), 1);
    assert_eq!(shown(&plan, Chip::Skipped).len(), 1);
    assert_eq!(shown(&plan, Chip::Update).len(), 1);
    let (chip, label) = kind_of(&plan.actions[1]);
    assert_eq!((chip, label), (Chip::Copy, "Copy"));
    let (path, size, why) = describe(&plan.actions[1]);
    assert!(path.starts_with("Trips\\IMG_") && size.is_some() && why == "New on the drive");
    let delete = plan
        .actions
        .iter()
        .find(|a| kind_of(a).1 == "Delete")
        .unwrap();
    assert_eq!(describe(delete).2, "Moved to the archive");
    let text = summary(&plan);
    assert!(
        text.starts_with("Copy 1,204 (") && text.contains("Update 31"),
        "{text}"
    );
    assert!(
        text.contains("Delete \u{203a} archive 412") && text.ends_with("Skipped 5"),
        "{text}"
    );
}

#[test]
fn a_preview_waits_for_its_plan_and_knows_whose_it_is() {
    let job = fake::config().drives[0].jobs[1].clone();
    let mut preview = Preview::new("Backup-64", "d-backup", &job);
    assert!(
        preview.plan().is_none()
            && preview.is("d-backup", "j-pics")
            && !preview.is("d-key", "j-pics")
    );
    preview.set(Err("nope".to_owned()));
    assert!(preview.plan().is_none());
    preview.set(Ok(fake::plan(3, None)));
    assert!(preview.plan().is_some());
}

#[test]
fn run_sentences_and_tones_cover_every_status() {
    let mut run = fake::last("j-arch", "Archive", Status::Errors, 311, fake::two_errors());
    assert_eq!(status_sentence(&run), "Done with 2 errors");
    let cases = [
        (Status::Done, "Done", Tone::Ok),
        (Status::Cancelled, "Stopped", Tone::Muted),
        (
            Status::Removed,
            "The drive was removed during the run",
            Tone::Warn,
        ),
        (
            Status::NoSpace,
            "Not enough free space: 5 bytes are needed and 1 are free",
            Tone::Caution,
        ),
        (Status::Failed, "Failed: It broke", Tone::Warn),
    ];
    run.detail = "5 bytes are needed and 1 are free".to_owned();
    for (status, text, tone) in cases {
        run.status = status;
        if status == Status::Failed {
            run.detail = "It broke.".to_owned();
        }
        assert_eq!(status_sentence(&run), text);
        assert_eq!(status_tone(status), tone);
    }
}

#[test]
fn job_lines_and_mode_words() {
    let backup = fake::config().drives.remove(0);
    assert_eq!(
        job_sub(&backup.jobs[0]),
        "C:\\Users\\demo\\Documents\\Work \u{203a} Work"
    );
    assert_eq!(
        job_sub(&backup.jobs[2]),
        "encrypted vault file \u{203a} .sweeploom-sync"
    );
    assert_eq!(
        (mode_text(Mode::Copy), mode_text(Mode::Mirror)),
        ("Copy", "Mirror")
    );
}
