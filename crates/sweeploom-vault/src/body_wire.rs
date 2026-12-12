//! Wire shapes of the version 2 body. Output borrows the items, so no secret is copied.

use serde::{Deserialize, Serialize};
use zeroize::Zeroizing;

use super::Entry;
use super::body_v1::StoredPasskey;
use crate::items::{Category, Field, FieldKind, Item, PastSecret};

#[derive(Serialize)]
pub(super) struct Needs {
    pub(super) needs: &'static str,
}

#[derive(Serialize)]
pub(super) struct Guard {
    pub(super) name: &'static str,
    pub(super) token: Needs,
}

#[derive(Serialize)]
pub(super) struct BodyOut<'a> {
    pub(super) schema: u64,
    pub(super) items: [Guard; 1],
    pub(super) records: Vec<RecordOut<'a>>,
}

#[derive(Serialize)]
pub(super) struct RecordOut<'a> {
    name: &'a str,
    item: ItemOut<'a>,
    passkey: Option<&'a StoredPasskey>,
}

#[derive(Serialize)]
struct ItemOut<'a> {
    title: &'a str,
    category: Category,
    fields: Vec<FieldWire<&'a str>>,
    notes: &'a str,
    tags: &'a [String],
    favorite: bool,
    targets: &'a [String],
    sequence: Option<&'a str>,
    created_ms: i64,
    modified_ms: i64,
    secret_changed_ms: Option<i64>,
    trashed_ms: Option<i64>,
    history: Vec<PastWire<&'a str>>,
}

#[derive(Serialize, Deserialize)]
struct FieldWire<S> {
    id: String,
    label: String,
    kind: FieldKind,
    value: S,
}

#[derive(Serialize, Deserialize)]
struct PastWire<S> {
    value: S,
    replaced_ms: i64,
}

impl<'a> RecordOut<'a> {
    pub(super) fn of(entry: &'a Entry) -> Self {
        let item = &entry.item;
        Self {
            name: &item.name,
            item: ItemOut {
                title: &item.title,
                category: item.category,
                fields: item
                    .fields
                    .iter()
                    .map(|one| FieldWire {
                        id: one.id.clone(),
                        label: one.label.clone(),
                        kind: one.kind,
                        value: one.value.as_str(),
                    })
                    .collect(),
                notes: item.notes.as_str(),
                tags: &item.tags,
                favorite: item.favorite,
                targets: &item.targets,
                sequence: item.sequence.as_deref(),
                created_ms: item.created_ms,
                modified_ms: item.modified_ms,
                secret_changed_ms: item.secret_changed_ms,
                trashed_ms: item.trashed_ms,
                history: item
                    .history
                    .iter()
                    .map(|past| PastWire {
                        value: past.value.as_str(),
                        replaced_ms: past.replaced_ms,
                    })
                    .collect(),
            },
            passkey: entry.passkey.as_ref(),
        }
    }
}

#[derive(Deserialize)]
pub(super) struct BodyIn {
    pub(super) records: Vec<RecordIn>,
}

#[derive(Deserialize)]
pub(super) struct RecordIn {
    name: String,
    item: ItemIn,
    #[serde(default)]
    passkey: Option<StoredPasskey>,
}

#[derive(Deserialize)]
struct ItemIn {
    title: String,
    category: Category,
    #[serde(default)]
    fields: Vec<FieldWire<String>>,
    #[serde(default)]
    notes: String,
    #[serde(default)]
    tags: Vec<String>,
    #[serde(default)]
    favorite: bool,
    #[serde(default)]
    targets: Vec<String>,
    #[serde(default)]
    sequence: Option<String>,
    created_ms: i64,
    modified_ms: i64,
    #[serde(default)]
    secret_changed_ms: Option<i64>,
    #[serde(default)]
    trashed_ms: Option<i64>,
    #[serde(default)]
    history: Vec<PastWire<String>>,
}

impl RecordIn {
    pub(super) fn into_entry(self) -> Entry {
        let wire = self.item;
        Entry {
            item: Item {
                name: self.name,
                title: wire.title,
                category: wire.category,
                fields: wire
                    .fields
                    .into_iter()
                    .map(|one| Field {
                        id: one.id,
                        label: one.label,
                        kind: one.kind,
                        value: Zeroizing::new(one.value),
                    })
                    .collect(),
                notes: Zeroizing::new(wire.notes),
                tags: wire.tags,
                favorite: wire.favorite,
                targets: wire.targets,
                sequence: wire.sequence,
                created_ms: wire.created_ms,
                modified_ms: wire.modified_ms,
                secret_changed_ms: wire.secret_changed_ms,
                trashed_ms: wire.trashed_ms,
                history: wire
                    .history
                    .into_iter()
                    .map(|past| PastSecret {
                        value: Zeroizing::new(past.value),
                        replaced_ms: past.replaced_ms,
                    })
                    .collect(),
            },
            passkey: self.passkey,
        }
    }
}
