//! Item operations: round trip of every category, keep, history, conflicts, trash, health.

use std::path::PathBuf;

use zeroize::Zeroizing;

use super::*;
use crate::crypto::KdfParams;
use crate::items::{Field, FieldKind};
use crate::{create_with, items, put_token, remove_item, unlock};

pub(crate) fn scratch_vault(tag: &str) -> (PathBuf, PathBuf, Dek) {
    use std::sync::atomic::{AtomicU64, Ordering};
    static N: AtomicU64 = AtomicU64::new(0);
    let id = N.fetch_add(1, Ordering::Relaxed);
    let root = std::env::temp_dir().join(format!("sweeploom-v2-{tag}-{}-{id}", std::process::id()));
    let _ = std::fs::remove_dir_all(&root);
    let folder = root.join("vault");
    create_with(&folder, "test-pass-ok", KdfParams::FAST).unwrap();
    let dek = unlock(&folder, "test-pass-ok").unwrap();
    (root, folder, dek)
}

pub(crate) fn f(id: &str, kind: FieldKind, value: &str) -> Field {
    Field {
        id: id.to_owned(),
        label: id.to_uppercase(),
        kind,
        value: Zeroizing::new(value.to_owned()),
    }
}

pub(crate) fn draft(title: &str, category: Category, fields: Vec<Field>) -> ItemDraft {
    ItemDraft {
        name: None,
        title: title.to_owned(),
        category,
        fields,
        notes: Zeroizing::new(String::new()),
        tags: Vec::new(),
        favorite: false,
        targets: Vec::new(),
        sequence: None,
        base_modified_ms: None,
        keep: Vec::new(),
    }
}

fn every_category() -> Vec<ItemDraft> {
    let mut login = draft(
        "GitHub (work)",
        Category::Login,
        vec![
            f("username", FieldKind::Text, "demo"),
            f("password", FieldKind::Secret, "gh-secret-1"),
            f("url", FieldKind::Url, "https://github.com/login"),
            f("totp", FieldKind::Totp, "JBSWY3DPEHPK3PXP"),
        ],
    );
    login.targets = vec!["site:github.com".to_owned()];
    login.tags = vec!["work".to_owned(), "WORK".to_owned()];
    login.favorite = true;
    vec![
        login,
        draft(
            "Home Wi-Fi",
            Category::Password,
            vec![f("password", FieldKind::Secret, "wifi-pw")],
        ),
        draft(
            "OpenAI API",
            Category::Token,
            vec![f("secret", FieldKind::Secret, "sk-demo")],
        ),
        draft(
            "Recovery codes",
            Category::Note,
            vec![f("note", FieldKind::Note, "one\ntwo")],
        ),
        draft(
            "Visa ending 4242",
            Category::Card,
            vec![
                f("number", FieldKind::Secret, "4242 4242 4242 4242"),
                f("expiry", FieldKind::MonthYear, "12/29"),
            ],
        ),
        draft(
            "Alex Demo",
            Category::Identity,
            vec![f("email", FieldKind::Email, "a@example.com")],
        ),
    ]
}

#[test]
fn every_category_round_trips_without_secrets_in_summaries() {
    let (root, folder, dek) = scratch_vault("round");
    let mut names = Vec::new();
    for one in every_category() {
        names.push(save_item(&folder, &dek, &one, 10).unwrap().name);
    }
    assert_eq!(names[0], "github-work");
    let all = summaries(&folder, &dek, 20, 365).unwrap();
    assert_eq!(all.len(), 6);
    let text = serde_json::to_string(&all).unwrap();
    for secret in [
        "gh-secret-1",
        "wifi-pw",
        "sk-demo",
        "one\\ntwo",
        "4242 4242",
        "JBSWY3DP",
    ] {
        assert!(!text.contains(secret), "{secret} leaked");
    }
    let login = &all[0];
    assert_eq!(
        (login.subtitle.as_str(), login.has_totp, login.favorite),
        ("demo", true, true)
    );
    assert_eq!(login.tags, ["work"]);
    assert_eq!(login.targets, ["site:github.com"]);
    assert_eq!(all[4].subtitle, "•••• 4242");
    assert!(
        all[5]
            .non_secret
            .contains(&("email".to_owned(), "a@example.com".to_owned()))
    );
    let full = item(&folder, &dek, "github-work").unwrap();
    assert_eq!(full.fields.len(), 4);
    assert_eq!(full.secret_changed_ms, Some(10));
    assert_eq!(
        field_secret(&folder, &dek, "recovery-codes", "note")
            .unwrap()
            .as_str(),
        "one\ntwo"
    );
    let raw = std::fs::read_to_string(crate::vault_file(&folder)).unwrap();
    assert!(!raw.contains("gh-secret-1") && !raw.contains("GitHub"));
    let _ = std::fs::remove_dir_all(root);
}

#[test]
fn keep_preserves_untouched_secrets_and_history_keeps_five() {
    let (root, folder, dek) = scratch_vault("keep");
    let first = draft(
        "Site",
        Category::Login,
        vec![
            f("username", FieldKind::Text, "u"),
            f("password", FieldKind::Secret, "pw-0"),
        ],
    );
    let name = save_item(&folder, &dek, &first, 1).unwrap().name;
    let mut edit = draft(
        "Site renamed",
        Category::Login,
        vec![
            f("username", FieldKind::Text, "u2"),
            f("password", FieldKind::Secret, ""),
        ],
    );
    edit.name = Some(name.clone());
    edit.keep = vec!["password".to_owned()];
    edit.base_modified_ms = Some(1);
    save_item(&folder, &dek, &edit, 2).unwrap();
    let kept = item(&folder, &dek, &name).unwrap();
    assert_eq!(util::value(&kept, "password"), Some("pw-0"));
    assert!(kept.history.is_empty() && kept.secret_changed_ms == Some(1));
    for n in 1..=7 {
        let mut next = draft(
            "Site",
            Category::Login,
            vec![f("password", FieldKind::Secret, &format!("pw-{n}"))],
        );
        next.name = Some(name.clone());
        save_item(&folder, &dek, &next, 10 + n).unwrap();
    }
    let done = item(&folder, &dek, &name).unwrap();
    let past: Vec<&str> = done.history.iter().map(|old| old.value.as_str()).collect();
    assert_eq!(past, ["pw-6", "pw-5", "pw-4", "pw-3", "pw-2"]);
    assert_eq!(done.history[0].replaced_ms, 17);
    assert_eq!(done.secret_changed_ms, Some(17));
    let _ = std::fs::remove_dir_all(root);
}

#[test]
fn stale_edits_and_bad_drafts_are_refused() {
    let (root, folder, dek) = scratch_vault("changed");
    let name = save_item(&folder, &dek, &draft("A", Category::Password, vec![]), 5)
        .unwrap()
        .name;
    let mut stale = draft("A2", Category::Password, vec![]);
    stale.name = Some(name.clone());
    stale.base_modified_ms = Some(4);
    assert!(matches!(
        save_item(&folder, &dek, &stale, 6),
        Err(Error::Changed)
    ));
    assert!(save_item(&folder, &dek, &draft(" ", Category::Note, vec![]), 6).is_err());
    let twice = vec![f("x", FieldKind::Text, "1"), f("x", FieldKind::Text, "2")];
    assert!(save_item(&folder, &dek, &draft("B", Category::Note, twice), 6).is_err());
    let bad_totp = vec![f("totp", FieldKind::Totp, "not base32!")];
    assert!(save_item(&folder, &dek, &draft("C", Category::Login, bad_totp), 6).is_err());
    assert!(save_item(&folder, &dek, &draft("D", Category::Passkey, vec![]), 6).is_err());
    let cyrillic = save_item(&folder, &dek, &draft("Почта", Category::Note, vec![]), 7).unwrap();
    assert!(cyrillic.name.starts_with("item-"));
    let again = save_item(&folder, &dek, &draft("A", Category::Password, vec![]), 8).unwrap();
    assert_eq!(again.name, "a-2");
    assert_eq!(again.migrated, None);
    let _ = std::fs::remove_dir_all(root);
}

#[test]
fn trash_restore_and_purge() {
    let (root, folder, dek) = scratch_vault("trash");
    put_token(&folder, &dek, "old", "t1").unwrap();
    put_token(&folder, &dek, "new", "t2").unwrap();
    put_token(&folder, &dek, "kept", "t3").unwrap();
    assert!(
        purge_item(&folder, &dek, "kept").is_err(),
        "only trashed items"
    );
    let now = crate::files::now_ms();
    remove_item(&folder, &dek, "new").unwrap();
    trash_item(&folder, &dek, "old", now - 31 * DAY_MS).unwrap();
    assert_eq!(
        items(&folder, &dek).unwrap().len(),
        1,
        "items() hides trashed"
    );
    assert!(
        summaries(&folder, &dek, now, 0)
            .unwrap()
            .iter()
            .filter(|row| row.trashed)
            .count()
            == 2
    );
    assert!(crate::token(&folder, &dek, "new").is_err());
    restore_item(&folder, &dek, "new").unwrap();
    assert_eq!(crate::token(&folder, &dek, "new").unwrap(), "t2");
    assert_eq!(purge_trash(&folder, &dek, 30 * DAY_MS).unwrap(), 1);
    assert!(matches!(item(&folder, &dek, "old"), Err(Error::Unknown(_))));
    trash_item(&folder, &dek, "kept", now).unwrap();
    purge_item(&folder, &dek, "kept").unwrap();
    set_favorite(&folder, &dek, "new", true).unwrap();
    assert!(item(&folder, &dek, "new").unwrap().favorite);
    let _ = std::fs::remove_dir_all(root);
}

#[test]
fn health_flags_weak_reused_and_old() {
    let (root, folder, dek) = scratch_vault("health");
    let pw = |title: &str, value: &str| {
        draft(
            title,
            Category::Login,
            vec![f("password", FieldKind::Secret, value)],
        )
    };
    save_item(&folder, &dek, &pw("VPN", "Shared-Pass-9-xyz!Q"), 1).unwrap();
    save_item(&folder, &dek, &pw("Router", "Shared-Pass-9-xyz!Q"), 1).unwrap();
    save_item(&folder, &dek, &pw("Weak", "admin123"), 1).unwrap();
    put_token(&folder, &dek, "migrated", "tok-unknown-age").unwrap();
    let now = 500 * DAY_MS;
    let all = summaries(&folder, &dek, now, 365).unwrap();
    let by = |title: &str| all.iter().find(|row| row.title == title).unwrap().health;
    assert_eq!(by("VPN").reused, 1);
    assert_eq!(by("Router").reused, 1);
    assert!(by("Weak").weak && !by("VPN").weak);
    assert!(by("VPN").old, "changed at 1 ms, 500 days ago");
    assert!(
        !summaries(&folder, &dek, now, 0).unwrap()[0].health.old,
        "0 = never"
    );
    remove_item(&folder, &dek, "router").unwrap();
    let after = summaries(&folder, &dek, 2, 365).unwrap();
    assert_eq!(
        after
            .iter()
            .find(|row| row.title == "VPN")
            .unwrap()
            .health
            .reused,
        0
    );
    assert!(!after.iter().any(|row| row.health.old));
    let _ = std::fs::remove_dir_all(root);
}
