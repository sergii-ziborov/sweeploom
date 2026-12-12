//! Tests of the field list helpers.

use super::*;
use sweeploom_vault::Health;

fn item(category: Category, fields: &[(&str, FieldKind)]) -> ItemSummary {
    ItemSummary {
        name: "x".into(),
        title: "X".into(),
        category,
        subtitle: String::new(),
        tags: Vec::new(),
        favorite: false,
        modified_ms: 0,
        trashed: false,
        has_totp: false,
        urls: Vec::new(),
        fields: fields
            .iter()
            .map(|(id, kind)| FieldMeta {
                id: (*id).into(),
                label: (*id).into(),
                kind: *kind,
                len: 5,
            })
            .collect(),
        non_secret: Vec::new(),
        targets: Vec::new(),
        sequence: None,
        health: Health::default(),
    }
}

#[test]
fn the_main_secret_is_the_first_secret_field_or_the_note() {
    let login = item(
        Category::Login,
        &[
            ("username", FieldKind::Text),
            ("password", FieldKind::Secret),
            ("totp", FieldKind::Totp),
        ],
    );
    assert_eq!(main_secret_id(&login), Some("password"));
    let note = item(Category::Note, &[("note", FieldKind::Note)]);
    assert_eq!(main_secret_id(&note), Some("note"));
    assert_eq!(
        main_secret_id(&item(Category::Identity, &[("name", FieldKind::Text)])),
        None
    );
}

#[test]
fn secrets_expiry_and_notes_are_hidden_and_plain_fields_are_not() {
    let card = item(
        Category::Card,
        &[
            ("number", FieldKind::Secret),
            ("expiry", FieldKind::MonthYear),
            ("holder", FieldKind::Text),
        ],
    );
    let hidden: Vec<bool> = card.fields.iter().map(is_hidden).collect();
    assert_eq!(hidden, vec![true, true, false]);
}

#[test]
fn codes_and_dots_read_well() {
    assert_eq!(format_code("123456"), "123 456");
    assert_eq!(format_code("12345678"), "1234 5678");
    assert_eq!(dots(2).chars().count(), 8);
    assert_eq!(dots(40).chars().count(), 12);
}
