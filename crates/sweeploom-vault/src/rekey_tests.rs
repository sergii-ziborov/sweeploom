//! Change passphrase, with and without a new data key, and the restore after a failure.

use std::path::{Path, PathBuf};

use super::rekey::{FAIL_AFTER, OUTBOX_ROOT, open_sealed};
use super::tests::scratch_vault;
use super::*;
use crate::crypto::KdfParams;
use crate::{bind_hello, bind_prf, hello_slot, items, prf_view, put_token, token, unlock};

fn with_pins(root: &Path, folder: &Path, dek: &Dek) -> (PathBuf, Option<String>) {
    let repo = root.join("repo");
    std::fs::create_dir_all(repo.join("notes")).unwrap();
    std::fs::write(repo.join("notes/a.txt"), b"pin-a").unwrap();
    std::fs::write(repo.join("notes/b.txt"), b"pin-b").unwrap();
    let paths = ["notes".to_owned()];
    let report = crate::sync_repo(folder, dek, "work", &repo, &paths, None).unwrap();
    assert_eq!(report.action, "push");
    (repo, report.head)
}

fn pins(folder: &Path) -> Vec<PathBuf> {
    let mut out = vec![folder.join("snap.idx")];
    for entry in std::fs::read_dir(folder.join("b")).unwrap() {
        out.push(entry.unwrap().path());
    }
    out.sort();
    out
}

fn has_prefix(folder: &Path, prefix: &str) -> bool {
    std::fs::read_dir(folder).unwrap().any(|entry| {
        entry
            .unwrap()
            .file_name()
            .to_string_lossy()
            .starts_with(prefix)
    })
}

#[test]
fn a_new_passphrase_without_a_new_key() {
    let (root, folder, dek) = scratch_vault("rewrap");
    put_token(&folder, &dek, "openai", "sk-keep").unwrap();
    let done = change_passphrase(&folder, &dek, "new-pass-ok", KdfParams::FAST, false).unwrap();
    assert!(done.new_dek.is_none());
    assert!(done.backup.is_file());
    assert!(unlock(&folder, "test-pass-ok").is_err());
    let again = unlock(&folder, "new-pass-ok").unwrap();
    assert_eq!(again.as_bytes(), dek.as_bytes());
    assert_eq!(token(&folder, &again, "openai").unwrap(), "sk-keep");
    assert!(change_passphrase(&folder, &dek, "short", KdfParams::FAST, false).is_err());
    let _ = std::fs::remove_dir_all(root);
}

#[test]
fn a_new_key_locks_out_the_old_key_everywhere() {
    let (root, folder, dek) = scratch_vault("rekey");
    put_token(&folder, &dek, "openai", "sk-rotate").unwrap();
    let (repo, head) = with_pins(&root, &folder, &dek);
    bind_prf(&folder, &dek, "example.com", b"cred", &[1; 32], &[2; 32]).unwrap();
    bind_hello(&folder, &dek, "pc1", "key", &[3; 32], &[4; 64]).unwrap();
    let done = change_passphrase(&folder, &dek, "new-pass-ok", KdfParams::FAST, true).unwrap();
    let new = done.new_dek.expect("new key");
    assert_ne!(new.as_bytes(), dek.as_bytes());
    assert!(
        items(&folder, &dek).is_err(),
        "old key cannot open the body"
    );
    for path in pins(&folder) {
        assert!(open_sealed(&path, &dek).is_err(), "{}", path.display());
        assert!(open_sealed(&path, &new).is_ok());
    }
    assert!(prf_view(&folder).unwrap().is_none());
    assert!(hello_slot(&folder, "pc1").unwrap().is_none());
    assert!(done.backup.is_file() && has_prefix(&folder, "vault.slv.pre-rekey-"));
    assert!(has_prefix(&folder, "pre-rekey-"));
    assert_eq!(
        unlock(&folder, "new-pass-ok").unwrap().as_bytes(),
        new.as_bytes()
    );
    assert_eq!(token(&folder, &new, "openai").unwrap(), "sk-rotate");
    let paths = ["notes".to_owned()];
    let same = crate::sync_repo(&folder, &new, "work", &repo, &paths, head.as_deref()).unwrap();
    assert_eq!(same.action, "same");
    let _ = std::fs::remove_dir_all(root);
}

#[test]
fn a_new_key_also_reseals_waiting_outboxes() {
    let (root, folder, dek) = scratch_vault("outbox");
    let (repo, head) = with_pins(&root, &folder, &dek);
    std::fs::write(repo.join("notes/a.txt"), b"pin-a-two").unwrap();
    let boxes = root.join("app").join("vault-outbox");
    let outbox = boxes.join("work.bin");
    let paths = ["notes".to_owned()];
    crate::enqueue(&outbox, &dek, "work", &repo, &paths, head.as_deref()).unwrap();
    let foreign = boxes.join("other.bin");
    std::fs::write(&foreign, [7_u8; 64]).unwrap();
    OUTBOX_ROOT.with(|cell| *cell.borrow_mut() = Some(root.join("app")));
    let done = change_passphrase(&folder, &dek, "new-pass-ok", KdfParams::FAST, true);
    OUTBOX_ROOT.with(|cell| *cell.borrow_mut() = None);
    let new = done.unwrap().new_dek.expect("new key");
    assert!(open_sealed(&outbox, &dek).is_err());
    assert_eq!(std::fs::read(&foreign).unwrap(), [7_u8; 64]);
    let saved = std::fs::read_dir(&folder)
        .unwrap()
        .map(|entry| entry.unwrap().path())
        .find(|path| {
            path.is_dir()
                && path
                    .file_name()
                    .is_some_and(|name| name.to_string_lossy().starts_with("pre-rekey-"))
        })
        .expect("pre-rekey directory");
    assert!(
        !saved.join("outbox").exists(),
        "local outbox content never goes into the vault folder"
    );
    let left = std::fs::read_dir(&boxes).unwrap().flatten();
    assert!(
        left.map(|e| e.file_name().to_string_lossy().into_owned())
            .all(|name| !name.starts_with("pre-rekey-")),
        "the outbox copies under the retired key are gone after success"
    );
    let drained = crate::drain_outbox(&folder, &new, &outbox).unwrap();
    assert_eq!(drained.expect("outbox drains").action, "push");
    let _ = std::fs::remove_dir_all(root);
}

#[test]
fn a_failure_while_resealing_restores_everything() {
    let (root, folder, dek) = scratch_vault("restore");
    put_token(&folder, &dek, "openai", "sk-restore").unwrap();
    with_pins(&root, &folder, &dek);
    let before: Vec<Vec<u8>> = pins(&folder)
        .iter()
        .map(|path| std::fs::read(path).unwrap())
        .collect();
    FAIL_AFTER.with(|cell| cell.set(Some(2)));
    let failed = change_passphrase(&folder, &dek, "new-pass-ok", KdfParams::FAST, true);
    FAIL_AFTER.with(|cell| cell.set(None));
    assert!(failed.is_err());
    let after: Vec<Vec<u8>> = pins(&folder)
        .iter()
        .map(|path| std::fs::read(path).unwrap())
        .collect();
    assert_eq!(before, after, "pins files are back");
    for path in pins(&folder) {
        assert!(open_sealed(&path, &dek).is_ok());
    }
    assert!(unlock(&folder, "new-pass-ok").is_err());
    let old = unlock(&folder, "test-pass-ok").unwrap();
    assert_eq!(token(&folder, &old, "openai").unwrap(), "sk-restore");
    let _ = std::fs::remove_dir_all(root);
}
