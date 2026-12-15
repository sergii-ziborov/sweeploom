//! Tests of the drive identity rules and of the rows built from the guard's state.

use sweeploom_devices::fake::stick;

use std::time::SystemTime;

use super::state::*;
use super::{Ask, DriveId, RowState};

const GUID: &str = "\\\\?\\Volume{11111111-2222-3333-4444-555555555555}\\";
const MARKER: &str = "5f2c41d0-7a6b-4e81-9a3d-0123456789ab";

fn key() -> KeyDrive {
    KeyDrive {
        id: DriveId("d-1".into()),
        name: "Backup".into(),
        serial: 7,
        serial_history: Vec::new(),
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
fn serial_and_marker_match_the_drive_and_a_copy_with_a_new_serial_asks() {
    let ident = stick(GUID, 7, "BACKUP");
    assert_eq!(match_drive(&key(), &ident, Some(MARKER)), Identity::Exact);
    let copy = stick(GUID, 99, "BACKUP");
    let asks = Identity::NeedsConfirm(Ask::SerialChanged);
    assert_eq!(match_drive(&key(), &copy, Some(MARKER)), asks);
    assert!(!asks.is_sure() && asks.ask() == Some(Ask::SerialChanged));
    let upper = MARKER.to_uppercase();
    assert_eq!(match_drive(&key(), &ident, Some(&upper)), Identity::Exact);
    assert_eq!(match_drive(&key(), &copy, Some(&upper)), asks);
    let mut nameless = copy;
    nameless.serial = None;
    assert_eq!(match_drive(&key(), &nameless, Some(MARKER)), asks);
}

#[test]
fn a_serial_the_person_already_accepted_is_not_asked_about_again() {
    let mut known = key();
    known.adopt_serial(99);
    assert_eq!((known.serial, known.serial_history.clone()), (99, vec![7]));
    let old = stick(GUID, 7, "BACKUP");
    let new = stick(GUID, 99, "BACKUP");
    assert_eq!(match_drive(&known, &old, Some(MARKER)), Identity::Exact);
    assert_eq!(match_drive(&known, &new, Some(MARKER)), Identity::Exact);
    let third = stick(GUID, 5, "BACKUP");
    assert_eq!(
        match_drive(&known, &third, Some(MARKER)),
        Identity::NeedsConfirm(Ask::SerialChanged)
    );
}

#[test]
fn a_missing_marker_asks_and_a_foreign_marker_or_serial_is_not_the_drive() {
    let ident = stick(GUID, 7, "BACKUP");
    let asks = Identity::NeedsConfirm(Ask::MarkerMissing);
    assert_eq!(match_drive(&key(), &ident, None), asks);
    assert_eq!(
        match_drive(&key(), &ident, Some("other")),
        Identity::NoMatch
    );
    let other = stick(GUID, 8, "BACKUP");
    assert_eq!(match_drive(&key(), &other, None), Identity::NoMatch);
    let copy = stick(GUID, 99, "BACKUP");
    assert_eq!(match_drive(&key(), &copy, Some("other")), Identity::NoMatch);
    assert!(!asks.is_sure() && asks.ask() == Some(Ask::MarkerMissing));
    assert!(Identity::Exact.is_sure() && Identity::SerialOnly.is_sure());
    assert!(!Identity::NoMatch.is_sure() && Identity::NoMatch.ask().is_none());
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
    state.identity = Some(Identity::NeedsConfirm(Ask::SerialChanged));
    assert!(state.row(&key()).attention);
    assert_eq!(state.row(&key()).ask, Some(Ask::SerialChanged));
    assert!(!state.row(&key()).sure);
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
