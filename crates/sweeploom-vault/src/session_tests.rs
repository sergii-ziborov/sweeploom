//! Session v2: idle expiry, touch, lock during touch, clock skew, v1 files, seals.

use super::*;
use crate::seal::PlainSeal;
use crate::{Error, Result as VaultResult};
use zeroize::Zeroizing;

const MIN: i64 = 60_000;

fn layout(tag: &str) -> Layout {
    let root = std::env::temp_dir().join(format!("sweeploom-session-{tag}-{}", std::process::id()));
    let _ = std::fs::remove_dir_all(&root);
    std::fs::create_dir_all(&root).unwrap();
    Layout { root }
}

fn key() -> Dek {
    Dek::from_bytes([7; 32])
}

/// A stand-in for DPAPI: flips every byte.
struct FlipSeal;

impl SessionSeal for FlipSeal {
    fn seal(&self, dek: &[u8]) -> VaultResult<Vec<u8>> {
        Ok(dek.iter().map(|byte| !byte).collect())
    }
    fn open(&self, sealed: &[u8]) -> VaultResult<Zeroizing<Vec<u8>>> {
        if sealed.len() != 32 {
            return Err(Error::Bad("seal".to_owned()));
        }
        Ok(Zeroizing::new(sealed.iter().map(|byte| !byte).collect()))
    }
    fn kind(&self) -> &'static str {
        "dpapi"
    }
}

#[test]
fn idle_expiry_clears_both_files() {
    let layout = layout("idle");
    layout
        .save_at(&PlainSeal, Path::new("V"), &key(), 1800, 1_000)
        .unwrap();
    layout.touch_at(10 * MIN, || {}).unwrap();
    assert!(
        layout
            .load_at(&PlainSeal, 10 * MIN + 29 * MIN)
            .unwrap()
            .is_some()
    );
    assert!(
        layout
            .load_at(&PlainSeal, 10 * MIN + 31 * MIN)
            .unwrap()
            .is_none()
    );
    assert!(!layout.session_file().exists() && !layout.touch_file().exists());
    layout
        .save_at(&PlainSeal, Path::new("V"), &key(), 0, 1_000)
        .unwrap();
    assert!(
        layout
            .load_at(&PlainSeal, 1_000 + 900 * MIN)
            .unwrap()
            .is_some(),
        "0 = never"
    );
}

#[test]
fn touch_is_rate_limited_and_never_writes_the_key_file() {
    let layout = layout("touch");
    layout
        .save_at(&PlainSeal, Path::new("V"), &key(), 1800, 0)
        .unwrap();
    let before = std::fs::read(layout.session_file()).unwrap();
    let mut writes = 0;
    for now in [MIN, MIN + 10_000, MIN + 59_000, 2 * MIN + 1, 2 * MIN + 2] {
        layout.touch_at(now, || writes += 1).unwrap();
    }
    assert_eq!(writes, 2);
    assert_eq!(std::fs::read(layout.session_file()).unwrap(), before);
    assert_eq!(
        layout.session_info().unwrap().unwrap().last_used_ms,
        2 * MIN + 1
    );
    layout.clear_session().unwrap();
    layout
        .touch_at(10 * MIN, || panic!("no session, no write"))
        .unwrap();
    assert!(!layout.touch_file().exists());
}

#[test]
fn a_lock_during_touch_wins() {
    let layout = layout("race");
    layout
        .save_at(&PlainSeal, Path::new("V"), &key(), 1800, 0)
        .unwrap();
    layout
        .touch_at(MIN, || layout.clear_session().unwrap())
        .unwrap();
    assert!(!layout.session_file().exists(), "the session stays gone");
    assert!(layout.touch_file().exists(), "a dead touch file may remain");
    assert!(layout.load_at(&PlainSeal, 2 * MIN).unwrap().is_none());
    layout
        .save_at(&PlainSeal, Path::new("V"), &key(), 1800, 3 * MIN)
        .unwrap();
    let info = layout.session_info().unwrap().unwrap();
    assert_eq!(info.last_used_ms, 3 * MIN, "an old touch file is ignored");
}

#[test]
fn a_touch_file_of_another_session_is_ignored() {
    let layout = layout("other");
    layout
        .save_at(&PlainSeal, Path::new("V"), &key(), 1800, 0)
        .unwrap();
    wire::write_json(
        &layout.touch_file(),
        &Touch {
            session_id: "someone-else".to_owned(),
            last_used_ms: 100 * MIN,
        },
    )
    .unwrap();
    assert_eq!(layout.session_info().unwrap().unwrap().last_used_ms, 0);
    assert!(layout.load_at(&PlainSeal, 31 * MIN).unwrap().is_none());
}

#[test]
fn a_clock_set_back_expires_and_extremes_do_not_overflow() {
    let layout = layout("clock");
    layout
        .save_at(&PlainSeal, Path::new("V"), &key(), 1800, 100 * MIN)
        .unwrap();
    assert!(
        layout
            .load_at(&PlainSeal, 100 * MIN - 6 * MIN)
            .unwrap()
            .is_none()
    );
    assert!(wire::expired(1800, i64::MIN, i64::MAX));
    assert!(wire::expired(1800, i64::MAX, i64::MIN));
    assert!(wire::expired(0, i64::MAX, 0));
    assert!(
        !wire::expired(0, i64::MIN, i64::MAX),
        "never expires by age"
    );
    assert!(!wire::expired(u32::MAX, 0, 1_000 * MIN));
}

fn write_v1(layout: &Layout, age: std::time::Duration) {
    let path = layout.roaming_session_file();
    let text = format!(
        "{{\"folder\":\"D:\\\\Vault\",\"dek\":\"{}\"}}",
        "07".repeat(32)
    );
    std::fs::write(&path, text).unwrap();
    let file = std::fs::File::options().write(true).open(&path).unwrap();
    file.set_modified(std::time::SystemTime::now() - age)
        .unwrap();
}

#[test]
fn version_1_files_expire_or_move_to_version_2() {
    let old = layout("v1-old");
    write_v1(&old, std::time::Duration::from_secs(31 * 60));
    assert!(old.load_session_with(&PlainSeal).unwrap().is_none());
    assert!(!old.roaming_session_file().exists());
    let fresh = layout("v1-fresh");
    write_v1(&fresh, std::time::Duration::from_secs(60));
    let (folder, dek) = fresh.load_session_with(&PlainSeal).unwrap().unwrap();
    assert_eq!(folder, PathBuf::from("D:\\Vault"));
    assert_eq!(dek.as_bytes(), &[7; 32]);
    let text = std::fs::read_to_string(fresh.session_file()).unwrap();
    assert!(
        text.contains("\"version\":2") && !text.contains(&"07".repeat(32)),
        "{text}"
    );
    let info = fresh.session_info().unwrap().unwrap();
    assert_eq!(info.idle_s, 1800);
    assert!(
        files::now_ms() - info.unlocked_ms >= 59_000,
        "unlocked at the file's mtime"
    );
}

#[test]
fn a_transient_session_read_error_is_not_an_absent_session() {
    let layout = layout("transient-io");
    layout
        .save_at(&PlainSeal, Path::new("V"), &key(), 1800, 1_000)
        .unwrap();
    std::fs::remove_file(layout.session_file()).unwrap();
    std::fs::create_dir(layout.session_file()).unwrap();

    let error = match layout.load_at(&PlainSeal, 2_000) {
        Err(error) => error,
        Ok(_) => panic!("a directory read error became a session result"),
    };

    assert!(matches!(error, Error::Io(_)));
}

#[test]
fn a_reader_without_the_seal_sees_locked_and_keeps_the_file() {
    let layout = layout("seal");
    layout
        .save_at(&FlipSeal, Path::new("V"), &key(), 1800, files::now_ms())
        .unwrap();
    let text = std::fs::read_to_string(layout.session_file()).unwrap();
    assert!(text.contains("\"seal\":\"dpapi\""));
    assert!(layout.load_session_with(&PlainSeal).unwrap().is_none());
    assert!(layout.session_file().exists());
    let (_, dek) = layout.load_session_with(&FlipSeal).unwrap().unwrap();
    assert_eq!(dek.as_bytes(), &[7; 32]);
    layout.save_session(Path::new("V"), &key()).unwrap();
    assert!(
        layout.load_session_with(&FlipSeal).unwrap().is_some(),
        "plain opens for all"
    );
    layout.clear_session().unwrap();
    assert!(layout.load_session().unwrap().is_none());
}
