//! The one-time rewrite of vault copies written before the strip: names kept, yank-safe, one bad
//! file never stops the others. The strip is the stand-in of `tests_vault_strip`.

use std::fs;

use crate::clock::days_from_civil;
use crate::fs::StdFs;
use crate::names::part_name;
use crate::tests_util::{FlakyFs, Fx, fx};
use crate::tests_vault_strip::{copies, leaks, strip, vault_dir, with_hello};
use crate::types::TargetFsKind;
use crate::vault_keep::{self, State};
use crate::{StripReport, strip_vault_copies};
fn plant(f: &Fx, secs: &[(u32, State, Vec<u8>)]) {
    let dir = vault_dir(f);
    fs::create_dir_all(&dir).unwrap();
    for (day, state, bytes) in secs {
        let name =
            vault_keep::name_for(days_from_civil(2026, 12, *day) * 86_400 + 9 * 3600, *state);
        fs::write(dir.join(name), bytes).unwrap();
    }
}

fn bytes_of(f: &Fx, day: u32, state: State) -> Vec<u8> {
    let name = vault_keep::name_for(days_from_civil(2026, 12, day) * 86_400 + 9 * 3600, state);
    fs::read(vault_dir(f).join(name)).unwrap()
}

#[test]
fn old_copies_with_hello_are_rewritten_under_their_names_and_new_ones_are_left() {
    let f = fx(TargetFsKind::ExFat);
    let clean = strip(&with_hello("two")).unwrap();
    plant(
        &f,
        &[
            (1, State::Verified, with_hello("one")),
            (2, State::Verified, clean.clone()),
            (3, State::Unverified, with_hello("three")),
        ],
    );
    let r = strip_vault_copies(&f.roots.meta, &[], &StdFs, &strip).unwrap();
    assert_eq!(
        r,
        StripReport {
            rewritten: 2,
            unchanged: 1,
            parts_removed: 0,
            failed: Vec::new()
        }
    );
    assert!(leaks(&f).is_empty());
    assert_eq!(bytes_of(&f, 2, State::Verified), clean, "untouched");
    assert_eq!(
        bytes_of(&f, 1, State::Verified),
        strip(&with_hello("one")).unwrap()
    );
    let names: Vec<_> = copies(&f).into_iter().map(|(n, _)| n).collect();
    assert_eq!(
        names.len(),
        3,
        "no part file or extra copy is left: {names:?}"
    );
    // The rewrite is once: the next arrival finds nothing to do.
    let again = strip_vault_copies(&f.roots.meta, &[], &StdFs, &strip).unwrap();
    assert_eq!((again.rewritten, again.unchanged), (0, 3));
}

#[test]
fn one_bad_copy_is_a_warning_and_the_others_are_still_rewritten() {
    let f = fx(TargetFsKind::ExFat);
    plant(
        &f,
        &[
            (1, State::Verified, with_hello("one")),
            (2, State::Damaged, b"{\"truncated\":".to_vec()),
            (3, State::Verified, with_hello("three")),
        ],
    );
    let r = strip_vault_copies(&f.roots.meta, &[], &StdFs, &strip).unwrap();
    assert_eq!(r.rewritten, 2);
    assert_eq!(r.failed.len(), 1);
    assert!(r.failed[0].0.ends_with(".damaged.json"));
    assert_eq!(
        bytes_of(&f, 2, State::Damaged),
        b"{\"truncated\":",
        "the bad file is left as it was"
    );
}

#[test]
fn a_yank_between_the_part_file_and_the_rename_keeps_the_old_copy() {
    let f = fx(TargetFsKind::ExFat);
    let old = with_hello("one");
    plant(&f, &[(1, State::Verified, old.clone())]);
    // read_dir, read, create_dir_all and create_part pass; the rename finds the drive gone.
    let flaky = FlakyFs {
        swap_after_ops: Some(4),
        ..FlakyFs::default()
    };
    let r = strip_vault_copies(&f.roots.meta, &[], &flaky, &strip).unwrap();
    assert_eq!((r.rewritten, r.failed.len()), (0, 1));
    assert_eq!(
        bytes_of(&f, 1, State::Verified),
        old,
        "the old copy is whole"
    );
    let name = vault_keep::name_for(
        days_from_civil(2026, 12, 1) * 86_400 + 9 * 3600,
        State::Verified,
    );
    let part = vault_dir(&f).join(part_name(&name));
    assert_eq!(
        fs::read(part).unwrap(),
        strip(&old).unwrap(),
        "the part file is complete"
    );
    assert_eq!(vault_keep::list(&StdFs, &vault_dir(&f)).unwrap().len(), 1);
}

#[test]
fn a_failed_write_leaves_every_copy_and_no_part_file() {
    let f = fx(TargetFsKind::ExFat);
    plant(
        &f,
        &[
            (1, State::Verified, with_hello("one")),
            (2, State::Verified, with_hello("two")),
        ],
    );
    let flaky = FlakyFs {
        fail_write_after: Some(0),
        ..FlakyFs::default()
    };
    let r = strip_vault_copies(&f.roots.meta, &[], &flaky, &strip).unwrap();
    assert_eq!((r.rewritten, r.failed.len()), (0, 2), "each file is tried");
    assert_eq!(bytes_of(&f, 1, State::Verified), with_hello("one"));
    assert_eq!(bytes_of(&f, 2, State::Verified), with_hello("two"));
    assert_eq!(copies(&f).len(), 2, "no part file stays");
}

#[test]
fn a_drive_without_vault_copies_has_nothing_to_rewrite() {
    let f = fx(TargetFsKind::ExFat);
    assert_eq!(
        strip_vault_copies(&f.roots.meta, &[], &StdFs, &strip).unwrap(),
        StripReport::default()
    );
}
