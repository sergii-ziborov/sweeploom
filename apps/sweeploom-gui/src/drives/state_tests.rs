//! Tests of the drive identity rules and of the rows built from the guard's state.

use sweeploom_devices::fake::stick;

use std::time::SystemTime;

use super::state::*;
use super::{DriveId, RowState};

const GUID: &str = "\\\\?\\Volume{11111111-2222-3333-4444-555555555555}\\";
const MARKER: &str = "5f2c41d0-7a6b-4e81-9a3d-0123456789ab";

fn key() -> KeyDrive {
    KeyDrive {
        id: DriveId("d-1".into()),
        name: "Backup".into(),
        serial: 7,
        marker: MARKER.into(),
        fs: "exFAT".into(),
        size: 64_021_856_256,
        serial_only: false,
        auto_start: true,
        lock_on_removal: true,
        lock_vault: true,
        has_jobs: true,
    }
}

#[test]
fn serial_and_marker_match_the_drive_and_a_changed_serial_still_matches_by_marker() {
    let ident = stick(GUID, 7, "BACKUP");
    assert_eq!(match_drive(&key(), &ident, Some(MARKER)), Identity::Exact);
    let cloned = stick(GUID, 99, "BACKUP");
    assert_eq!(
        match_drive(&key(), &cloned, Some(MARKER)),
        Identity::MarkerOnly
    );
    let upper = MARKER.to_uppercase();
    assert_eq!(match_drive(&key(), &ident, Some(&upper)), Identity::Exact);
}

#[test]
fn a_missing_marker_asks_and_a_foreign_marker_or_serial_is_not_the_drive() {
    let ident = stick(GUID, 7, "BACKUP");
    assert_eq!(match_drive(&key(), &ident, None), Identity::NeedsConfirm);
    assert_eq!(
        match_drive(&key(), &ident, Some("other")),
        Identity::NoMatch
    );
    let other = stick(GUID, 8, "BACKUP");
    assert_eq!(match_drive(&key(), &other, None), Identity::NoMatch);
    assert!(!Identity::NeedsConfirm.is_sure());
}

#[test]
fn a_key_only_drive_matches_on_serial_size_and_file_system() {
    let only = KeyDrive {
        serial_only: true,
        ..key()
    };
    let ident = stick(GUID, 7, "KEY");
    assert_eq!(match_drive(&only, &ident, None), Identity::SerialOnly);
    let mut smaller = ident.clone();
    smaller.size -= 1;
    assert_eq!(match_drive(&only, &smaller, None), Identity::NoMatch);
    let mut fat = ident;
    fat.fs = "FAT32".into();
    assert_eq!(match_drive(&only, &fat, None), Identity::NoMatch);
}

#[test]
fn a_locked_volume_matches_by_size_and_size_changes_over_one_percent_warn() {
    let mut ident = stick(GUID, 7, "X");
    ident.serial = None;
    assert!(locked_may_be(&key(), &ident));
    ident.size = ident.size / 100 * 98;
    assert!(!locked_may_be(&key(), &ident) && size_changed(&key(), &ident));
    ident.size = 0;
    assert!(!locked_may_be(&key(), &ident) && !size_changed(&key(), &ident));
}

#[test]
fn rows_follow_the_phase_and_the_run_and_flag_what_needs_a_person() {
    let mut state = DriveState::new();
    assert_eq!(state.row(&key()).state, RowState::Absent);
    assert!(!state.row(&key()).present);
    state.phase = Phase::Present;
    state.ident = Some(stick(GUID, 7, "BACKUP"));
    state.identity = Some(Identity::Exact);
    assert_eq!(state.row(&key()).letter, Some('E'));
    assert!(matches!(state.row(&key()).state, RowState::Idle { .. }));
    state.run = Run::Running(42);
    assert_eq!(state.row(&key()).state, RowState::Running { pct: 42 });
    state.run = Run::NeedsReview;
    assert!(state.row(&key()).attention);
    state.run = Run::Idle;
    state.identity = Some(Identity::NeedsConfirm);
    assert!(state.row(&key()).attention);
}

#[test]
fn clearing_a_volume_keeps_the_last_run_and_the_tooltip_names_the_activity() {
    let mut state = DriveState::new();
    let at = SystemTime::now();
    (state.last, state.last_done, state.guid) = (Some(at), true, Some(GUID.into()));
    state.clear_volume();
    assert!(state.guid.is_none() && state.last == Some(at) && state.last_done);
    let mut live = DriveState::new();
    live.phase = Phase::Present;
    live.run = Run::Running(40);
    assert_eq!(
        tooltip(&[live.row(&key())]).as_deref(),
        Some("Syncing Backup 40%")
    );
    assert_eq!(tooltip(&[state.row(&key())]), None);
}
