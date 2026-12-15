use std::time::Duration;

use super::*;
use crate::consent;
use crate::crypto::KdfParams;
use crate::items::Category;
use crate::session::Layout;
use body_v2::Entry;

fn scratch() -> std::path::PathBuf {
    use std::sync::atomic::{AtomicU64, Ordering};
    static N: AtomicU64 = AtomicU64::new(0);
    let id = N.fetch_add(1, Ordering::Relaxed);
    let path = std::env::temp_dir().join(format!("sweeploom-vault-{}-{id}", std::process::id()));
    let _ = std::fs::remove_dir_all(&path);
    std::fs::create_dir_all(&path).unwrap();
    path
}

#[test]
fn token_roundtrip_hides_the_secret_on_disk() {
    let root = scratch();
    let folder = root.join("vault");
    create_with(&folder, "test-pass-ok", KdfParams::FAST).unwrap();
    let dek = unlock(&folder, "test-pass-ok").unwrap();
    put_token(&folder, &dek, "openai", "super-secret-token").unwrap();
    let raw = std::fs::read_to_string(vault_file(&folder)).unwrap();
    assert!(!raw.contains("super-secret-token"));
    assert_eq!(
        token(&folder, &dek, "openai").unwrap(),
        "super-secret-token"
    );
    assert!(unlock(&folder, "wrong-pass").is_err());
    let view = items(&folder, &dek).unwrap();
    let text = serde_json::to_string(&view).unwrap();
    assert!(!text.contains("super-secret-token"));
    assert_eq!(view[0].kind, "token");
    let _ = std::fs::remove_dir_all(root);
}

#[test]
fn passkey_public_view_can_sign() {
    let root = scratch();
    let folder = root.join("vault");
    create_with(&folder, "test-pass-ok", KdfParams::FAST).unwrap();
    let dek = unlock(&folder, "test-pass-ok").unwrap();
    let created = create_passkey(&folder, &dek, "gpt", "chatgpt.com", "ada@example.com").unwrap();
    assert!(!created.public_cose.is_empty());
    assert!(created.credential_id.len() > 10);
    let listed = serde_json::to_string(&items(&folder, &dek).unwrap()).unwrap();
    assert!(!listed.contains("private"));
    assert!(sign_passkey(&folder, &dek, "gpt", b"challenge").is_ok());
    let _ = std::fs::remove_dir_all(root);
}

#[test]
fn approval_gates_the_wait() {
    struct Approve;
    impl consent::ConsentChannel for Approve {
        fn ask(&self, _: &consent::Pending, _: Duration) -> crate::Result<()> {
            Ok(())
        }
    }
    let root = scratch();
    let dir = root.join("pending");
    let request = consent::submit(&dir, "token", "openai", "reveal openai").unwrap();
    consent::wait(&dir, &request, &Approve, Duration::from_secs(2)).unwrap();
    assert!(consent::pending(&dir).unwrap().is_empty());
    let _ = std::fs::remove_dir_all(root);
}

#[test]
fn same_key_tells_one_vault_from_another() {
    let root = scratch();
    let (one, two) = (root.join("one"), root.join("two"));
    create_with(&one, "test-pass-ok", KdfParams::FAST).unwrap();
    create_with(&two, "test-pass-ok", KdfParams::FAST).unwrap();
    let first = unlock(&one, "test-pass-ok").unwrap();
    assert!(first.same_key(&unlock(&one, "test-pass-ok").unwrap()));
    assert!(!first.same_key(&unlock(&two, "test-pass-ok").unwrap()));
    let _ = std::fs::remove_dir_all(root);
}

#[test]
fn session_reopens_the_same_folder() {
    let root = scratch();
    let folder = root.join("vault");
    create_with(&folder, "test-pass-ok", KdfParams::FAST).unwrap();
    let dek = unlock(&folder, "test-pass-ok").unwrap();
    put_token(&folder, &dek, "openai", "super-secret-token").unwrap();
    let layout = Layout {
        root: root.join("app"),
    };
    layout.save_session(&folder, &dek).unwrap();
    let (saved, loaded) = layout.load_session().unwrap().unwrap();
    assert_eq!(saved, folder);
    assert_eq!(
        token(&saved, &loaded, "openai").unwrap(),
        "super-secret-token"
    );
    layout.clear_session().unwrap();
    assert!(layout.load_session().unwrap().is_none());
    let _ = std::fs::remove_dir_all(root);
}

#[test]
fn two_writers_without_the_process_mutex_lose_nothing() {
    let root = scratch();
    let folder = root.join("vault");
    create_with(&folder, "test-pass-ok", KdfParams::FAST).unwrap();
    let dek = unlock(&folder, "test-pass-ok").unwrap();
    std::thread::scope(|scope| {
        for side in ["a", "b"] {
            let (folder, dek) = (&folder, &dek);
            scope.spawn(move || {
                for n in 0..10 {
                    let name = format!("{side}-{n}");
                    let mut tries = 0;
                    loop {
                        let made = write::mutate_shared(folder, dek, |entries| {
                            let mut item = body_v2::blank(&name, &name, Category::Note, 1);
                            item.favorite = true;
                            entries.push(Entry {
                                item,
                                passkey: None,
                            });
                            Ok(())
                        });
                        match made {
                            Ok(_) => break,
                            Err(Error::Changed) if tries < 5 => tries += 1,
                            Err(error) => panic!("{error}"),
                        }
                    }
                }
            });
        }
    });
    assert_eq!(items(&folder, &dek).unwrap().len(), 20);
    assert_eq!(body::read_file(&folder).unwrap().revision, 20);
    let _ = std::fs::remove_dir_all(root);
}

#[test]
fn a_moved_revision_refuses_the_write_and_a_held_lock_is_busy() {
    let root = scratch();
    let folder = root.join("vault");
    create_with(&folder, "test-pass-ok", KdfParams::FAST).unwrap();
    let dek = unlock(&folder, "test-pass-ok").unwrap();
    let mut stale = body::read_file(&folder).unwrap();
    let base = stale.revision;
    put_token(&folder, &dek, "openai", "sk").unwrap();
    assert!(matches!(
        write::commit(&folder, base, &mut stale),
        Err(Error::Changed)
    ));
    assert_eq!(
        token(&folder, &dek, "openai").unwrap(),
        "sk",
        "nothing was written"
    );
    let held = lock::acquire(&folder).unwrap();
    let started = std::time::Instant::now();
    assert!(matches!(
        put_token(&folder, &dek, "late", "x"),
        Err(Error::Busy)
    ));
    assert!(started.elapsed() >= lock::BUDGET);
    drop(held);
    put_token(&folder, &dek, "late", "x").unwrap();
    let _ = std::fs::remove_dir_all(root);
}

#[test]
fn file_checks_tell_good_damaged_and_foreign_files_apart() {
    let root = scratch();
    let folder = root.join("vault");
    create_with(&folder, "test-pass-ok", KdfParams::FAST).unwrap();
    let dek = unlock(&folder, "test-pass-ok").unwrap();
    put_token(&folder, &dek, "openai", "sk").unwrap();
    let good = std::fs::read(vault_file(&folder)).unwrap();
    assert!(crate::check_structure(&good).is_ok());
    assert!(crate::verify_opens_bytes(&good, &dek).is_ok());
    assert!(crate::verify_opens_bytes(&good, &Dek::from_bytes([9; 32])).is_err());
    let truncated = &good[..good.len() / 2];
    assert!(crate::check_structure(truncated).is_err());
    assert!(crate::verify_opens_bytes(truncated, &dek).is_err());
    let text = String::from_utf8(good.clone()).unwrap();
    let body = body::read_file(&folder).unwrap().body;
    let flipped_char = if body.starts_with('0') { "1" } else { "0" };
    let flipped = text.replacen(&body, &format!("{flipped_char}{}", &body[1..]), 1);
    assert!(
        crate::check_structure(flipped.as_bytes()).is_ok(),
        "lengths still fine"
    );
    assert!(crate::verify_opens_bytes(flipped.as_bytes(), &dek).is_err());
    let short_nonce = text.replacen("\"body_nonce\": \"", "\"body_nonce\": \"00", 1);
    assert!(crate::check_structure(short_nonce.as_bytes()).is_err());
    assert!(crate::check_structure(b"{\"hello\":\"world\"}").is_err());
    assert!(crate::check_structure(b"PK\x03\x04 zip").is_err());
    let _ = std::fs::remove_dir_all(root);
}
