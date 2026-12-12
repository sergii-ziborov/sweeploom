//! Version 1 → 2: conversion, backup, the old-reader guard, header compatibility, and
//! body errors that carry no secret.

use std::path::Path;

use super::tests::scratch_vault;
use super::*;
use crate::crypto;
use crate::store::body_v1::{Record, Records, StoredLogin, StoredPasskey};
use crate::{items, login, sign_passkey, token, vault_file};

/// Rewrite the vault as a version 1 file: v1 header (no id, revision) and a v1 body.
pub(crate) fn make_v1(folder: &Path, dek: &Dek, records: &Records) {
    let plain = serde_json::to_vec(records).unwrap();
    write_raw(folder, dek, &plain, |file| {
        file.remove("id");
        file.remove("revision");
        file.insert("version".to_owned(), 1.into());
    });
}

fn write_raw(
    folder: &Path,
    dek: &Dek,
    plain: &[u8],
    header: impl FnOnce(&mut serde_json::Map<String, serde_json::Value>),
) {
    let path = vault_file(folder);
    let mut file: serde_json::Value =
        serde_json::from_slice(&std::fs::read(&path).unwrap()).unwrap();
    let object = file.as_object_mut().unwrap();
    let (nonce, sealed) = crypto::seal(dek.as_bytes(), plain).unwrap();
    object.insert("body_nonce".to_owned(), crypto::hex_encode(&nonce).into());
    object.insert("body".to_owned(), crypto::hex_encode(&sealed).into());
    header(object);
    std::fs::write(&path, serde_json::to_vec_pretty(&file).unwrap()).unwrap();
}

pub(crate) fn v1_records() -> Records {
    let key = crate::passkey::generate("chatgpt.com", "ada@example.com").unwrap();
    let b64 = body::b64;
    Records {
        items: vec![
            Record {
                name: "openai".to_owned(),
                token: Some("sk-v1-token".to_owned()),
                passkey: None,
                login: None,
            },
            Record {
                name: "vpn".to_owned(),
                token: None,
                passkey: None,
                login: Some(StoredLogin {
                    username: "ada".to_owned(),
                    password: "vpn-pass".to_owned(),
                    targets: vec!["app:FortiClient.exe".to_owned()],
                    sequence: Some("{USERNAME}{TAB}{PASSWORD}{ENTER}".to_owned()),
                }),
            },
            Record {
                name: "gpt".to_owned(),
                token: None,
                passkey: Some(StoredPasskey {
                    rp_id: key.rp_id.clone(),
                    user_name: key.user_name.clone(),
                    user_handle: b64(&key.user_handle),
                    credential_id: b64(&key.credential_id),
                    public_cose: b64(&key.public_cose),
                    private_pkcs8: b64(&key.private_pkcs8),
                }),
                login: None,
            },
        ],
    }
}

fn pin_repo(root: &Path) -> std::path::PathBuf {
    let repo = root.join("repo");
    std::fs::create_dir_all(repo.join("notes")).unwrap();
    std::fs::write(repo.join("notes/plan.txt"), b"pin-body").unwrap();
    repo
}

#[test]
fn a_version_1_vault_reads_as_items_and_keeps_its_pins() {
    let (root, folder, dek) = scratch_vault("v1read");
    make_v1(&folder, &dek, &v1_records());
    let repo = pin_repo(&root);
    let paths = ["notes/plan.txt".to_owned()];
    let pushed = crate::sync_repo(&folder, &dek, "work", &repo, &paths, None).unwrap();
    assert_eq!(pushed.action, "push");
    let all = summaries(&folder, &dek, 1, 365).unwrap();
    let kinds: Vec<Category> = all.iter().map(|row| row.category).collect();
    assert_eq!(kinds, [Category::Token, Category::Login, Category::Passkey]);
    assert_eq!(all[2].title, "chatgpt.com (ada@example.com)");
    assert_eq!(all[2].subtitle, "chatgpt.com");
    assert!(
        all.iter().all(|row| !row.health.old),
        "unknown age is never old"
    );
    let vpn = item(&folder, &dek, "vpn").unwrap();
    assert_eq!(vpn.secret_changed_ms, None);
    assert_eq!(vpn.targets, ["app:FortiClient.exe"]);
    assert_eq!(
        login(&folder, &dek, "vpn").unwrap().password.as_str(),
        "vpn-pass"
    );
    assert_eq!(token(&folder, &dek, "openai").unwrap(), "sk-v1-token");
    assert!(sign_passkey(&folder, &dek, "gpt", b"m").is_ok());
    crate::put_token(&folder, &dek, "after", "x").unwrap();
    let again = crate::sync_repo(&folder, &dek, "work", &repo, &paths, pushed.head.as_deref());
    assert_eq!(again.unwrap().action, "same");
    assert!(
        sign_passkey(&folder, &dek, "gpt", b"m").is_ok(),
        "private key survives v2"
    );
    let _ = std::fs::remove_dir_all(root);
}

fn backups(folder: &Path) -> Vec<String> {
    let mut names: Vec<String> = std::fs::read_dir(folder)
        .unwrap()
        .map(|entry| entry.unwrap().file_name().to_string_lossy().into_owned())
        .filter(|name| name.starts_with("vault.slv.v1-backup"))
        .collect();
    names.sort();
    names
}

#[test]
fn the_first_write_backs_up_the_version_1_file_once() {
    let (root, folder, dek) = scratch_vault("backup");
    make_v1(&folder, &dek, &v1_records());
    let original = std::fs::read(vault_file(&folder)).unwrap();
    let saved = save_item(
        &folder,
        &dek,
        &super::tests::draft("New", Category::Note, vec![]),
        3,
    );
    let backup = saved.unwrap().migrated.expect("first write migrates");
    assert_eq!(backup, folder.join("vault.slv.v1-backup.json"));
    assert_eq!(std::fs::read(&backup).unwrap(), original, "byte-identical");
    let header = body::read_file(&folder).unwrap();
    assert_eq!(header.version, 2);
    assert_eq!(header.id.as_deref().map(str::len), Some(16));
    crate::put_token(&folder, &dek, "second", "x").unwrap();
    assert_eq!(backups(&folder).len(), 1, "no second backup after v2");
    make_v1(&folder, &dek, &v1_records());
    crate::put_token(&folder, &dek, "third", "x").unwrap();
    let names = backups(&folder);
    assert_eq!(names.len(), 2);
    assert!(
        names
            .iter()
            .any(|name| name.starts_with("vault.slv.v1-backup-2")),
        "{names:?}"
    );
    let _ = std::fs::remove_dir_all(root);
}

#[test]
fn an_old_reader_refuses_the_version_2_body_and_the_guard_stays_hidden() {
    let (root, folder, dek) = scratch_vault("guard");
    crate::put_token(&folder, &dek, "openai", "sk").unwrap();
    let header = body::read_file(&folder).unwrap();
    let plain = crypto::open(
        dek.as_bytes(),
        &crypto::hex_decode(&header.body_nonce).unwrap(),
        &crypto::hex_decode(&header.body).unwrap(),
    )
    .unwrap();
    assert!(serde_json::from_slice::<Records>(&plain).is_err());
    let text = String::from_utf8(plain.to_vec()).unwrap();
    assert!(text.contains("~format"));
    let listed = serde_json::to_string(&items(&folder, &dek).unwrap()).unwrap();
    let summed = serde_json::to_string(&summaries(&folder, &dek, 0, 0).unwrap()).unwrap();
    assert!(!listed.contains("~format") && !summed.contains("~format"));
    write_raw(&folder, &dek, br#"{"schema":3,"records":[]}"#, |_| {});
    assert!(matches!(items(&folder, &dek), Err(Error::Newer)));
    write_raw(&folder, &dek, br#"{"schema":2,"records":[]}"#, |file| {
        file.insert("version".to_owned(), 3.into());
    });
    assert!(matches!(items(&folder, &dek), Err(Error::Newer)));
    let _ = std::fs::remove_dir_all(root);
}

#[test]
fn old_headers_open_and_future_fields_survive_header_writes() {
    let (root, folder, dek) = scratch_vault("header");
    crate::put_token(&folder, &dek, "openai", "sk").unwrap();
    let plain = super::write::open_body(&body::read_file(&folder).unwrap(), &dek).unwrap();
    let encoded = crate::store::body_v2::encode(&plain.entries).unwrap();
    write_raw(&folder, &dek, &encoded, |file| {
        file.remove("id");
        file.remove("revision");
        file.remove("hello");
        file.insert("future_field".to_owned(), serde_json::json!({"keep": true}));
    });
    assert_eq!(token(&folder, &dek, "openai").unwrap(), "sk");
    crate::bind_prf(&folder, &dek, "example.com", b"cred", &[1; 32], &[2; 32]).unwrap();
    let raw = std::fs::read_to_string(vault_file(&folder)).unwrap();
    assert!(
        raw.contains("future_field"),
        "header writes keep unknown fields"
    );
    let id = body::read_file(&folder)
        .unwrap()
        .id
        .expect("id regenerated");
    assert_eq!(id.len(), 16);
    assert_eq!(vault_id(&folder).unwrap(), id);
    crate::put_token(&folder, &dek, "more", "x").unwrap();
    assert!(
        std::fs::read_to_string(vault_file(&folder))
            .unwrap()
            .contains("future_field")
    );
    let _ = std::fs::remove_dir_all(root);
}

#[test]
fn body_errors_never_carry_a_secret() {
    let (root, folder, dek) = scratch_vault("bodyerr");
    let number = br#"{"schema":2,"records":[{"name":"x","item":{"title":"t","category":"login","fields":[{"id":"password","label":"P","kind":"secret","value":987654321}],"created_ms":1,"modified_ms":1}}]}"#;
    write_raw(&folder, &dek, number, |_| {});
    let error = items(&folder, &dek).unwrap_err();
    assert!(matches!(error, Error::BodyFormat { .. }), "{error}");
    assert!(!error.to_string().contains("987654321"), "{error}");
    let string = br#"{"schema":2,"records":[{"name":"x","item":"sk-secret-123"}]}"#;
    write_raw(&folder, &dek, string, |_| {});
    let error = items(&folder, &dek).unwrap_err().to_string();
    assert!(
        !error.contains("sk-secret-123") && error.contains("line 1"),
        "{error}"
    );
    let v1 = br#"{"items":[{"name":"x","token":{"needs":"sk-secret-123"}}]}"#;
    write_raw(&folder, &dek, v1, |_| {});
    assert!(
        !items(&folder, &dek)
            .unwrap_err()
            .to_string()
            .contains("sk-secret-123")
    );
    let _ = std::fs::remove_dir_all(root);
}
