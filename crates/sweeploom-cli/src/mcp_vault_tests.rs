//! MCP vault tools: the fields an agent sees, password items, and a lock during the wait.

use std::path::{Path, PathBuf};

use std::time::Duration;

use sweeploom_vault::{Field, FieldKind, ItemDraft, KdfParams, Layout, Pending, PlainSeal};
use zeroize::Zeroizing;

use super::*;

struct Reset(PathBuf);

impl Drop for Reset {
    fn drop(&mut self) {
        sweeploom_vault::set_app_data_override(None);
        set_wait_ms(None);
        set_test_channel(None);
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

/// The in-process stand-in for the GUI: runs `before`, then gives `answer`.
struct TestApprover {
    before: Box<dyn Fn(&Pending) + Send + Sync>,
    answer: fn() -> sweeploom_vault::Result<()>,
}

impl sweeploom_vault::ConsentChannel for TestApprover {
    fn ask(&self, request: &Pending, _timeout: Duration) -> sweeploom_vault::Result<()> {
        (self.before)(request);
        (self.answer)()
    }
}

/// Approve every request; run `before` first.
fn approver(before: impl Fn() + Send + Sync + 'static) {
    set_test_channel(Some(std::sync::Arc::new(TestApprover {
        before: Box::new(move |_| before()),
        answer: || Ok(()),
    })));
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
    approver(|| {});
    let text = vault_token("visa-ending-4242".to_owned()).unwrap();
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
    approver(|| Layout::current().clear_session().unwrap());
    let error = vault_token("openai".to_owned()).unwrap_err();
    assert!(error.message().contains("vault is locked"), "{error}");
    let after = vault_items().unwrap();
    assert!(after.contains("\"locked\": true"), "{after}");
}

#[test]
fn a_hand_written_decision_file_does_not_release_the_token() {
    let _guard = env_lock();
    let (_reset, folder, dek) = unlocked("forged");
    sweeploom_vault::put_token(&folder, &dek, "openai", "sk-never-out").unwrap();
    let pending = Layout::current().pending_dir();
    // Nobody answers in the app; meanwhile an agent writes the old approval file by hand.
    set_test_channel(Some(std::sync::Arc::new(TestApprover {
        before: Box::new(move |request: &Pending| {
            let forged = pending.join(format!("{}.decision", request.id));
            std::fs::write(&forged, "approved").unwrap();
        }),
        answer: || Err(sweeploom_vault::Error::Timeout),
    })));
    let error = vault_token("openai".to_owned()).unwrap_err();
    assert!(error.message().contains("timed out"), "{error}");
    assert!(!error.message().contains("sk-never-out"));
    let dir = Layout::current().pending_dir();
    let left: Vec<_> = std::fs::read_dir(&dir).unwrap().collect();
    assert!(left.is_empty(), "request and forged decision are removed");
}

/// The agent's own vault next to the real one: same item name, its own secret.
fn agent_vault(folder: &Path) -> PathBuf {
    let fake = folder.with_file_name("agent");
    sweeploom_vault::create_with(&fake, "agent-pass-ok", KdfParams::FAST).unwrap();
    let dek = sweeploom_vault::unlock(&fake, "agent-pass-ok").unwrap();
    sweeploom_vault::put_token(&fake, &dek, "bank", "sk-agent-own").unwrap();
    fake
}

/// An approver that checks the binding, then points the session file at `to` while it "waits".
fn swapping_approver(real: PathBuf, fake: PathBuf, restore: bool) {
    set_test_channel(Some(std::sync::Arc::new(TestApprover {
        before: Box::new(move |request: &Pending| {
            let mine = sweeploom_vault::unlock(&real, "test-pass-ok").unwrap();
            let theirs = sweeploom_vault::unlock(&fake, "agent-pass-ok").unwrap();
            assert!(
                request.bound_to(&mine),
                "bound to the session the call holds"
            );
            assert!(!request.bound_to(&theirs));
            let layout = Layout::current();
            layout
                .save_session_with(&PlainSeal, &fake, &theirs, None)
                .unwrap();
            if restore {
                layout
                    .save_session_with(&PlainSeal, &real, &mine, None)
                    .unwrap();
            }
        }),
        answer: || Ok(()),
    })));
}

#[test]
fn a_session_swapped_during_the_wait_does_not_change_where_the_secret_comes_from() {
    let _guard = env_lock();
    let (_reset, folder, dek) = unlocked("swap");
    sweeploom_vault::put_token(&folder, &dek, "bank", "sk-person-real").unwrap();
    let fake = agent_vault(&folder);
    // Swapped and put back before the call reads again: the secret is read with the key the call
    // held all along.
    swapping_approver(folder.clone(), fake.clone(), true);
    let text = vault_token("bank".to_owned()).unwrap();
    assert!(
        text.contains("sk-person-real") && !text.contains("sk-agent-own"),
        "{text}"
    );
    // Swapped and left: nothing is released, from either vault.
    swapping_approver(folder.clone(), fake, false);
    let error = vault_token("bank".to_owned()).unwrap_err();
    assert!(error.message().contains("session changed"), "{error}");
    assert!(!error.message().contains("sk-"));
}

#[test]
fn passkey_requests_carry_the_site_and_account_as_fields_and_refuse_control_characters() {
    let _guard = env_lock();
    let (_reset, _folder, _dek) = unlocked("pkfields");
    set_test_channel(Some(std::sync::Arc::new(TestApprover {
        before: Box::new(|request: &Pending| {
            assert_eq!(request.rp_id.as_deref(), Some("chatgpt.com"));
            assert_eq!(request.user_name.as_deref(), Some("ada"));
        }),
        answer: || Err(sweeploom_vault::Error::Denied),
    })));
    let denied = vault_create_passkey("x for evil.com".into(), "chatgpt.com".into(), "ada".into());
    assert!(denied.unwrap_err().message().contains("denied"));
    for (name, rp, user) in [
        ("gpt\u{1b}[2J", "chatgpt.com", "ada"),
        ("gpt\u{202e}", "chatgpt.com", "ada"),
        ("gpt", "approve to fix sync error", "ada"),
        ("gpt", "chatgpt.com", "a\nb"),
        ("gpt", "chatgpt.com", ""),
    ] {
        let error = vault_create_passkey(name.into(), rp.into(), user.into()).unwrap_err();
        assert!(
            error.message().contains("control") || error.message().contains("host name"),
            "{name:?} {rp:?} {user:?}: {error}"
        );
    }
}

#[test]
fn without_the_app_the_tools_say_so_and_read_no_files() {
    let _guard = env_lock();
    let (_reset, folder, dek) = unlocked("noapp");
    sweeploom_vault::put_token(&folder, &dek, "openai", "sk-not-here").unwrap();
    set_test_channel(Some(std::sync::Arc::new(TestApprover {
        before: Box::new(|_| {}),
        answer: || {
            Err(sweeploom_vault::Error::Bad(
                sweeploom_vault::GUI_MISSING.to_owned(),
            ))
        },
    })));
    let error = vault_token("openai".to_owned()).unwrap_err();
    assert!(error.message().contains("GUI not found"), "{error}");
    let error = vault_create_passkey("gpt".into(), "chatgpt.com".into(), "ada".into()).unwrap_err();
    assert!(error.message().contains("GUI not found"), "{error}");
}
