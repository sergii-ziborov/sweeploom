//! Tests of the item types: redacted Debug output and wire names.
use super::*;

fn field(kind: FieldKind, value: &str) -> Field {
    Field {
        id: "f".into(),
        label: "F".into(),
        kind,
        value: Zeroizing::new(value.to_owned()),
    }
}

#[test]
fn debug_output_never_contains_a_secret() {
    for kind in [FieldKind::Secret, FieldKind::Totp, FieldKind::Note] {
        let text = format!("{:?}", field(kind, "hunter2-secret"));
        assert!(!text.contains("hunter2"), "{text}");
        assert!(text.contains("<14 chars>"));
    }
    let shown = format!("{:?}", field(FieldKind::Text, "demo@example.com"));
    assert!(shown.contains("demo@example.com"), "plain text may show");
}

#[test]
fn items_drafts_and_history_hide_their_secrets_too() {
    let item = Item {
        name: "n".into(),
        title: "t".into(),
        category: Category::Login,
        fields: vec![field(FieldKind::Secret, "pw-value")],
        notes: Zeroizing::new("note-with-secret".into()),
        tags: Vec::new(),
        favorite: false,
        targets: Vec::new(),
        sequence: None,
        created_ms: 1,
        modified_ms: 2,
        secret_changed_ms: None,
        trashed_ms: None,
        history: vec![PastSecret {
            value: Zeroizing::new("old-pw".into()),
            replaced_ms: 3,
        }],
    };
    let text = format!("{item:?} {:?}", item.history[0]);
    assert!(!text.contains("pw-value") && !text.contains("note-with-secret"));
    assert!(!text.contains("old-pw"));
    let draft = ItemDraft {
        name: None,
        title: "t".into(),
        category: Category::Note,
        fields: item.fields.clone(),
        notes: Zeroizing::new("draft-note".into()),
        tags: Vec::new(),
        favorite: false,
        targets: Vec::new(),
        sequence: None,
        base_modified_ms: None,
        keep: Vec::new(),
    };
    assert!(!format!("{draft:?}").contains("pw-value"));
}

#[test]
fn names_on_the_wire_are_snake_case() {
    assert_eq!(
        serde_json::to_string(&Category::Token).unwrap(),
        "\"token\""
    );
    assert_eq!(
        serde_json::to_string(&FieldKind::MonthYear).unwrap(),
        "\"month_year\""
    );
    let kind: FieldKind = serde_json::from_str("\"totp\"").unwrap();
    assert!(kind.is_secret() && !FieldKind::Url.is_secret());
    assert_eq!(
        Health::default(),
        Health {
            weak: false,
            reused: 0,
            old: false
        }
    );
}
