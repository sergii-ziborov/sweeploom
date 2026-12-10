use std::path::PathBuf;

use super::*;
use crate::crypto::{self, KdfParams};
use crate::store::body_v1::Records;
use crate::{create_with, items, put_token, token, unlock, vault_file};

fn open() -> (PathBuf, PathBuf, Dek) {
    use std::sync::atomic::{AtomicU64, Ordering};
    static N: AtomicU64 = AtomicU64::new(0);
    let id = N.fetch_add(1, Ordering::Relaxed);
    let root = std::env::temp_dir().join(format!("sweeploom-login-{}-{id}", std::process::id()));
    let _ = std::fs::remove_dir_all(&root);
    let folder = root.join("vault");
    create_with(&folder, "test-pass-ok", KdfParams::FAST).unwrap();
    let dek = unlock(&folder, "test-pass-ok").unwrap();
    (root, folder, dek)
}

fn input(user: &str, pass: &str, targets: &[&str]) -> LoginInput {
    LoginInput {
        username: user.to_owned(),
        password: Zeroizing::new(pass.to_owned()),
        targets: targets.iter().map(|text| (*text).to_owned()).collect(),
        sequence: None,
    }
}

#[test]
fn round_trip_hides_the_password_and_cleans_fields() {
    let (root, folder, dek) = open();
    let mut fields = input(
        "ada",
        "hunter2-secret",
        &[" app:Forti.exe ", "", "APP:forti.EXE"],
    );
    fields.sequence = Some("  {USERNAME}{TAB}{PASSWORD}{ENTER} ".to_owned());
    put_login(&folder, &dek, "vpn", &fields, false).unwrap();
    let raw = std::fs::read_to_string(vault_file(&folder)).unwrap();
    assert!(!raw.contains("hunter2-secret"));
    let got = login(&folder, &dek, "vpn").unwrap();
    assert_eq!(got.username, "ada");
    assert_eq!(got.password.as_str(), "hunter2-secret");
    assert_eq!(got.targets, ["app:Forti.exe"]);
    assert_eq!(
        got.sequence.as_deref(),
        Some("{USERNAME}{TAB}{PASSWORD}{ENTER}")
    );
    let views = logins(&folder, &dek).unwrap();
    assert_eq!(views.len(), 1);
    assert!(!serde_json::to_string(&views).unwrap().contains("hunter2"));
    let listed = items(&folder, &dek).unwrap();
    assert_eq!(listed[0].kind, "login");
    assert!(listed[0].user_name.is_none());
    let _ = std::fs::remove_dir_all(root);
}

#[test]
fn validation_rejects_bad_input() {
    let (root, folder, dek) = open();
    assert!(put_login(&folder, &dek, "a b", &input("u", "p", &[]), false).is_err());
    assert!(put_login(&folder, &dek, "ok", &input("u", "", &[]), false).is_err());
    let long = "x".repeat(201);
    assert!(put_login(&folder, &dek, "ok", &input("u", "p", &[&long]), false).is_err());
    let many: Vec<String> = (0..33).map(|n| format!("app:a{n}")).collect();
    let many: Vec<&str> = many.iter().map(String::as_str).collect();
    assert!(put_login(&folder, &dek, "ok", &input("u", "p", &many), false).is_err());
    put_login(&folder, &dek, "ok", &input("", "p", &[]), false).unwrap();
    assert_eq!(login(&folder, &dek, "ok").unwrap().sequence, None);
    let _ = std::fs::remove_dir_all(root);
}

#[test]
fn replace_keeps_position_and_protects_other_kinds() {
    let (root, folder, dek) = open();
    put_login(&folder, &dek, "one", &input("a", "p1", &[]), false).unwrap();
    put_token(&folder, &dek, "tok", "token-secret").unwrap();
    put_login(&folder, &dek, "two", &input("b", "p2", &[]), false).unwrap();
    assert!(matches!(
        put_login(&folder, &dek, "one", &input("a", "p9", &[]), false),
        Err(Error::Exists)
    ));
    assert!(matches!(
        put_login(&folder, &dek, "tok", &input("a", "p9", &[]), true),
        Err(Error::NotLogin(_))
    ));
    assert!(matches!(
        put_login(&folder, &dek, "tok", &input("a", "p9", &[]), false),
        Err(Error::Exists)
    ));
    put_login(&folder, &dek, "one", &input("a2", "p9", &[]), true).unwrap();
    assert_eq!(login(&folder, &dek, "one").unwrap().password.as_str(), "p9");
    let names: Vec<_> = items(&folder, &dek)
        .unwrap()
        .into_iter()
        .map(|i| i.name)
        .collect();
    assert_eq!(names, ["one", "tok", "two"]);
    let _ = std::fs::remove_dir_all(root);
}

#[test]
fn old_records_without_login_still_load() {
    let (root, folder, dek) = open();
    put_token(&folder, &dek, "tok", "token-secret").unwrap();
    let plain =
        br#"{"items":[{"name":"old","token":"s3","passkey":null},{"name":"older","token":"s4"}]}"#;
    let parsed: Records = serde_json::from_slice(plain).unwrap();
    assert!(parsed.items.iter().all(|item| item.login.is_none()));
    let (nonce, sealed) = crypto::seal(dek.as_bytes(), plain).unwrap();
    let mut file: serde_json::Value =
        serde_json::from_str(&std::fs::read_to_string(vault_file(&folder)).unwrap()).unwrap();
    file["body_nonce"] = crypto::hex_encode(&nonce).into();
    file["body"] = crypto::hex_encode(&sealed).into();
    std::fs::write(vault_file(&folder), serde_json::to_vec(&file).unwrap()).unwrap();
    assert_eq!(items(&folder, &dek).unwrap().len(), 2);
    assert_eq!(token(&folder, &dek, "old").unwrap(), "s3");
    assert!(logins(&folder, &dek).unwrap().is_empty());
    put_login(&folder, &dek, "new", &input("u", "p", &[]), false).unwrap();
    assert_eq!(token(&folder, &dek, "old").unwrap(), "s3");
    let _ = std::fs::remove_dir_all(root);
}

#[test]
fn token_and_login_do_not_cross() {
    let (root, folder, dek) = open();
    put_login(&folder, &dek, "site", &input("u", "pw-secret", &[]), false).unwrap();
    put_token(&folder, &dek, "tok", "tk").unwrap();
    assert!(matches!(
        token(&folder, &dek, "site"),
        Err(Error::NotToken(_))
    ));
    assert!(matches!(
        login(&folder, &dek, "tok"),
        Err(Error::NotLogin(_))
    ));
    assert!(matches!(
        login(&folder, &dek, "nope"),
        Err(Error::Unknown(_))
    ));
    let _ = std::fs::remove_dir_all(root);
}

#[test]
fn debug_output_redacts_the_password() {
    let (root, folder, dek) = open();
    put_login(&folder, &dek, "site", &input("u", "pw-secret", &[]), false).unwrap();
    let got = login(&folder, &dek, "site").unwrap();
    let text = format!("{got:?} {:?}", input("u", "pw-secret", &[]));
    assert!(!text.contains("pw-secret"));
    assert!(text.contains("<redacted>"));
    let _ = std::fs::remove_dir_all(root);
}

#[test]
fn add_target_dedupes_and_remove_deletes() {
    let (root, folder, dek) = open();
    put_login(
        &folder,
        &dek,
        "site",
        &input("u", "p", &["site:github.com"]),
        false,
    )
    .unwrap();
    assert!(!add_login_target(&folder, &dek, "site", " SITE:GitHub.com ").unwrap());
    assert!(add_login_target(&folder, &dek, "site", "app:code.exe").unwrap());
    assert!(!add_login_target(&folder, &dek, "site", "app:CODE.exe").unwrap());
    assert_eq!(
        login(&folder, &dek, "site").unwrap().targets,
        ["site:github.com", "app:code.exe"]
    );
    assert!(add_login_target(&folder, &dek, "site", "  ").is_err());
    assert!(matches!(
        add_login_target(&folder, &dek, "nope", "app:x"),
        Err(Error::Unknown(_))
    ));
    put_token(&folder, &dek, "tok", "tk").unwrap();
    remove_item(&folder, &dek, "tok").unwrap();
    remove_item(&folder, &dek, "site").unwrap();
    assert!(matches!(
        remove_item(&folder, &dek, "site"),
        Err(Error::Unknown(_))
    ));
    assert!(items(&folder, &dek).unwrap().is_empty());
    let _ = std::fs::remove_dir_all(root);
}

#[test]
fn an_older_build_cannot_parse_a_login_record() {
    #[allow(dead_code)]
    #[derive(serde::Deserialize)]
    struct OldKey {
        rp_id: String,
    }
    #[allow(dead_code)]
    #[derive(serde::Deserialize)]
    struct OldRecord {
        name: String,
        token: Option<String>,
        passkey: Option<OldKey>,
    }
    #[derive(serde::Deserialize)]
    struct OldRecords {
        #[allow(dead_code)]
        items: Vec<OldRecord>,
    }
    let records = Records {
        items: vec![crate::store::body_v1::Record {
            name: "vpn".to_owned(),
            token: None,
            passkey: None,
            login: Some(crate::store::body_v1::StoredLogin {
                username: "u".to_owned(),
                password: "p".to_owned(),
                targets: Vec::new(),
                sequence: None,
            }),
        }],
    };
    let json = serde_json::to_vec(&records).unwrap();
    // An old build fails closed instead of rewriting records without `login`.
    assert!(serde_json::from_slice::<OldRecords>(&json).is_err());
    let back: Records = serde_json::from_slice(&json).unwrap();
    assert_eq!(back.items[0].login.as_ref().unwrap().password, "p");
    assert!(back.items[0].passkey.is_none());
}

#[test]
fn parallel_writers_lose_nothing() {
    let (root, folder, dek) = open();
    std::thread::scope(|scope| {
        for n in 0..8 {
            let (folder, dek) = (&folder, &dek);
            scope.spawn(move || {
                let name = format!("login-{n}");
                put_login(folder, dek, &name, &input("u", "p", &[]), false).unwrap();
            });
        }
    });
    assert_eq!(logins(&folder, &dek).unwrap().len(), 8);
    let leftovers = std::fs::read_dir(&folder)
        .unwrap()
        .filter(|entry| {
            entry
                .as_ref()
                .unwrap()
                .file_name()
                .to_string_lossy()
                .ends_with(".tmp")
        })
        .count();
    assert_eq!(leftovers, 0);
    let _ = std::fs::remove_dir_all(root);
}
