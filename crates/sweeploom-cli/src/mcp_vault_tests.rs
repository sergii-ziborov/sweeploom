//! MCP vault tools: the fields an agent sees, password items, and a lock during the wait.

use std::path::{Path, PathBuf};

use sweeploom_vault::{Field, FieldKind, ItemDraft, KdfParams, Layout, PlainSeal};
use zeroize::Zeroizing;

use super::*;

struct Reset(PathBuf);

impl Drop for Reset {
    fn drop(&mut self) {
        sweeploom_vault::set_app_data_override(None);
        set_wait_ms(None);
        seal::set_mcp_titles(None);
        let _ = std::fs::remove_dir_all(&self.0);
    }
}

fn unlocked(tag: &str) -> (Reset, PathBuf, Dek) {
    let root = std::env::temp_dir().join(format!("sweeploom-mcpv-{tag}-{}", std::process::id()));
    let _ = std::fs::remove_dir_all(&root);
    std::fs::create_dir_all(&root).unwrap();
    sweeploom_vault::set_app_data_override(Some(root.clone()));
    let folder = root.join("vault");
    sweeploom_vault::create_with(&folder, "test-pass-ok", KdfParams::FAST).unwrap();
    let dek = sweeploom_vault::unlock(&folder, "test-pass-ok").unwrap();
    Layout::current()
        .save_session_with(&PlainSeal, &folder, &dek, None)
        .unwrap();
    (Reset(root), folder, dek)
}

fn password_item(folder: &Path, dek: &Dek) {
    let draft = ItemDraft {
        name: None,
        title: "Visa ending 4242".to_owned(),
        category: Category::Password,
        fields: vec![Field {
            id: "password".to_owned(),
            label: "Password".to_owned(),
            kind: FieldKind::Secret,
            value: Zeroizing::new("pw-for-agent".to_owned()),
        }],
        notes: Zeroizing::new(String::new()),
        tags: vec!["work".to_owned()],
        favorite: false,
        targets: Vec::new(),
        sequence: None,
        base_modified_ms: None,
        keep: Vec::new(),
    };
    sweeploom_vault::save_item(folder, dek, &draft, 1).unwrap();
}

/// Approve the first request; run `before` first.
fn approver(before: impl FnOnce() + Send + 'static) -> std::thread::JoinHandle<()> {
    let pending = Layout::current().pending_dir();
    std::thread::spawn(move || {
        for _ in 0..200 {
            if let Ok(rows) = sweeploom_vault::pending(&pending)
                && let Some(row) = rows.first()
            {
                before();
                let _ = sweeploom_vault::approve(&pending, &row.id);
                return;
            }
            std::thread::sleep(std::time::Duration::from_millis(20));
        }
    })
}

#[test]
fn items_show_only_name_kind_category_and_tags() {
    let _guard = env_lock();
    let (_reset, folder, dek) = unlocked("items");
    password_item(&folder, &dek);
    sweeploom_vault::put_token(&folder, &dek, "openai", "sk-hidden").unwrap();
    let text = vault_items().unwrap();
    let value: serde_json::Value = serde_json::from_str(&text).unwrap();
    for row in value["items"].as_array().unwrap() {
        let mut keys: Vec<&str> = row
            .as_object()
            .unwrap()
            .keys()
            .map(String::as_str)
            .collect();
        keys.sort_unstable();
        assert_eq!(keys, ["category", "kind", "name", "tags"]);
    }
    assert!(!text.contains("Visa") && !text.contains("sk-hidden") && !text.contains("pw-for"));
    assert!(text.contains("\"work\""));
    seal::set_mcp_titles(Some(true));
    assert!(vault_items().unwrap().contains("Visa ending 4242"));
    assert!(
        Layout::current()
            .session_info()
            .unwrap()
            .unwrap()
            .last_used_ms
            > 0
    );
}

#[test]
fn password_items_are_revealed_after_approval() {
    let _guard = env_lock();
    let (_reset, folder, dek) = unlocked("password");
    set_wait_ms(Some(4_000));
    password_item(&folder, &dek);
    let waiter = approver(|| {});
    let text = vault_token("visa-ending-4242".to_owned()).unwrap();
    waiter.join().unwrap();
    assert!(text.contains("pw-for-agent"), "{text}");
    let rows = sweeploom_vault::pending(&Layout::current().pending_dir()).unwrap();
    assert!(rows.is_empty());
}

#[test]
fn a_lock_during_the_wait_wins() {
    let _guard = env_lock();
    let (_reset, folder, dek) = unlocked("locked");
    set_wait_ms(Some(4_000));
    sweeploom_vault::put_token(&folder, &dek, "openai", "sk-not-leaked").unwrap();
    let waiter = approver(|| Layout::current().clear_session().unwrap());
    let error = vault_token("openai".to_owned()).unwrap_err();
    waiter.join().unwrap();
    assert!(error.message().contains("vault is locked"), "{error}");
    let after = vault_items().unwrap();
    assert!(after.contains("\"locked\": true"), "{after}");
}
