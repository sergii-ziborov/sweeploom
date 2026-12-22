use super::*;
use sweeploom_exec::{DeleteMode, DeleteResult};

#[test]
fn request_delete_captures_a_real_target_and_defaults_to_standard() {
    let mut app = crate::app::for_tests();
    let home = app.locations.home.clone();
    std::fs::create_dir_all(&home).unwrap();
    let path = home.join("old.bin");
    std::fs::write(&path, b"old").unwrap();

    app.request_delete(std::slice::from_ref(&path));

    let Some(pending::Pending::Delete {
        targets,
        mode: DeleteMode::Standard,
        ..
    }) = &app.disk_actions.pending
    else {
        panic!("permanent confirmation was not created");
    };
    assert_eq!(targets.len(), 1);
    assert_eq!(targets[0].path, std::fs::canonicalize(&path).unwrap());
    std::fs::remove_file(path).unwrap();
}

#[test]
fn cleanup_delete_action_opens_permanent_confirmation() {
    let mut app = crate::app::for_tests();
    let home = app.locations.home.clone();
    std::fs::create_dir_all(&home).unwrap();
    let path = home.join("cleanup-delete.bin");
    std::fs::write(&path, b"old").unwrap();

    app.path_action(PathAction::Delete(path.clone()));

    assert!(matches!(
        app.disk_actions.pending,
        Some(pending::Pending::Delete {
            mode: DeleteMode::Standard,
            ..
        })
    ));
    std::fs::remove_file(path).unwrap();
}

#[test]
fn an_invalid_root_does_not_discard_valid_delete_targets() {
    let mut app = crate::app::for_tests();
    let home = app.locations.home.clone();
    std::fs::create_dir_all(&home).unwrap();
    let path = home.join("valid.bin");
    std::fs::write(&path, b"old").unwrap();

    app.request_delete(&[home.clone(), path.clone()]);

    let Some(pending::Pending::Delete { targets, notes, .. }) = &app.disk_actions.pending else {
        panic!("valid target must survive a mixed selection");
    };
    assert_eq!(targets.len(), 1);
    assert_eq!(notes.len(), 1);
    std::fs::remove_file(path).unwrap();
}

#[test]
fn permanent_confirmation_does_not_require_unrelated_process_evidence() {
    let app = crate::app::for_tests();
    let home = app.locations.home.clone();
    std::fs::create_dir_all(&home).unwrap();
    let path = home.join("confirm-process-evidence.bin");
    std::fs::write(&path, b"old").unwrap();
    let target = sweeploom_exec::prepare_delete(&path, &home).unwrap();
    let pending = pending::Pending::Delete {
        targets: vec![target],
        sizes: sizes::Sizes::known([3]),
        mode: DeleteMode::Standard,
        notes: Vec::new(),
    };

    assert!(!super::requires_process_evidence(&pending));
    std::fs::remove_file(path).unwrap();
}

#[test]
fn cancellation_is_not_busy_after_the_worker_finishes() {
    let mut app = crate::app::for_tests();
    let (tx, rx) = crossbeam_channel::bounded(1);
    app.disk_actions.delete.rx = Some(rx);
    app.disk_actions
        .delete
        .cancel
        .store(true, std::sync::atomic::Ordering::Relaxed);
    tx.send(super::delete::Event::Finished(DeleteResult::default()))
        .unwrap();

    app.poll_delete(&egui::Context::default());

    assert!(!app.disk_actions.busy());
    assert!(app.disk_actions.pending.is_none());
}

#[test]
fn removed_zoom_target_resets_and_invalidates_map_cache() {
    let mut app = crate::app::for_tests();
    let root = app.locations.home.join("old");
    app.disks.ui.zoom = Some(root.join("inner"));
    app.inventory_at = Some(1);

    app.apply_removed_paths(&[root]);

    assert_eq!(app.disks.ui.zoom, None);
    assert_ne!(app.inventory_at, Some(1));
}

#[test]
fn partial_deletion_message_never_claims_unconditional_success() {
    let result = DeleteResult {
        removed: vec![PathBuf::from("a")],
        failures: vec![sweeploom_exec::DeleteFailure {
            path: PathBuf::from("b"),
            message: "locked".into(),
            locked: true,
        }],
        deleted_entries: 4,
        cancelled: true,
    };
    let message = super::delete::result_message(&result);
    assert!(message.contains("1 item"));
    assert!(message.contains("1 failed"));
    assert!(message.contains("Cancelled"));
    assert!(message.contains("locked"));
}
