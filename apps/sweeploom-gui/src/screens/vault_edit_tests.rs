//! Tests of the edit form.

use super::*;
use sweeploom_vault::Health;

fn summary() -> ItemSummary {
    ItemSummary {
        name: "github".into(),
        title: "GitHub".into(),
        category: Category::Login,
        subtitle: "demo".into(),
        tags: vec!["work".into()],
        favorite: true,
        modified_ms: 42,
        trashed: false,
        has_totp: true,
        urls: vec!["https://github.com".into()],
        fields: vec![
            FieldMeta {
                id: "username".into(),
                label: "Username".into(),
                kind: FieldKind::Text,
                len: 4,
            },
            FieldMeta {
                id: "password".into(),
                label: "Password".into(),
                kind: FieldKind::Secret,
                len: 12,
            },
            FieldMeta {
                id: "totp".into(),
                label: "One-time code".into(),
                kind: FieldKind::Totp,
                len: 16,
            },
        ],
        non_secret: vec![("username".into(), "demo".into())],
        targets: vec!["site:github.com".into()],
        sequence: None,
        health: Health::default(),
    }
}

#[test]
fn an_existing_item_loads_no_secret_and_sends_its_secrets_back_as_keep() {
    let form = Form::of(&summary());
    assert!(form.fields.iter().all(|f| f.kind.is_secret() == f.stored));
    assert!(form.fields.iter().all(|f| !f.stored || f.value.is_empty()));
    assert!(!form.dirty());
    let draft = form.draft().unwrap();
    assert_eq!(draft.keep, vec!["password".to_owned(), "totp".to_owned()]);
    assert_eq!(draft.base_modified_ms, Some(42));
    assert!(
        draft
            .fields
            .iter()
            .find(|f| f.id == "password")
            .unwrap()
            .value
            .is_empty()
    );
    assert_eq!(draft.targets, vec!["site:github.com".to_owned()]);
}

#[test]
fn a_changed_secret_is_sent_and_not_kept() {
    let mut form = Form::of(&summary());
    let pass = form.fields.iter_mut().find(|f| f.id == "password").unwrap();
    pass.value = Zeroizing::new("n3w".into());
    pass.loaded = true;
    pass.changed = true;
    let draft = form.draft().unwrap();
    assert!(!draft.keep.contains(&"password".to_owned()));
    let sent = draft.fields.iter().find(|f| f.id == "password").unwrap();
    assert_eq!(sent.value.as_str(), "n3w");
}

#[test]
fn a_new_item_needs_a_title_and_keeps_nothing() {
    let mut form = Form::new(Category::Card);
    assert!(form.draft().is_err());
    form.title = "Visa".into();
    let draft = form.draft().unwrap();
    assert!(draft.keep.is_empty() && draft.name.is_none() && draft.fields.len() == 5);
    assert!(form.dirty());
}

#[test]
fn only_a_login_carries_quick_fill_rules() {
    let mut form = Form::new(Category::Password);
    form.title = "Wi-Fi".into();
    form.targets = vec!["site:x.com".into()];
    assert!(form.draft().unwrap().targets.is_empty());
    let mut login = Form::new(Category::Login);
    login.title = "L".into();
    login.recipe = Recipe {
        username: true,
        tab: true,
        enter: true,
    };
    let draft = login.draft().unwrap();
    assert_eq!(
        draft.sequence.as_deref(),
        Some("{USERNAME}{TAB}{PASSWORD}{ENTER}")
    );
}
