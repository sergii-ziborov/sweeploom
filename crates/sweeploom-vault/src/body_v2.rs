//! Version 2 body: one guard record in `items` (so an older SweepLoom refuses the vault
//! instead of rewriting it), and the items in `records`. Reads version 1 bodies too.

use serde::Deserialize;
use zeroize::Zeroizing;

use super::body_v1::{self, StoredPasskey};
use crate::items::{Category, Field, FieldKind, Item};
use crate::{Error, Result};
use wire::{BodyIn, BodyOut, Guard, Needs, RecordIn, RecordOut};

/// Body schema this build writes.
pub(crate) const SCHEMA: u64 = 2;

/// One stored item and, for a passkey, its private part (never in `Item`).
#[derive(Clone)]
pub(crate) struct Entry {
    pub(crate) item: Item,
    pub(crate) passkey: Option<StoredPasskey>,
}

/// A decrypted body.
pub(crate) struct Parsed {
    pub(crate) entries: Vec<Entry>,
    /// 1 for a version 1 body (converted in memory), 2 otherwise.
    pub(crate) schema: u64,
}

/// Field id of the secret whose history and health are tracked.
pub(crate) fn main_secret_id(category: Category) -> Option<&'static str> {
    match category {
        Category::Login | Category::Password => Some("password"),
        Category::Token => Some("secret"),
        _ => None,
    }
}

pub(crate) fn field(id: &str, label: &str, kind: FieldKind, value: &str) -> Field {
    Field {
        id: id.to_owned(),
        label: label.to_owned(),
        kind,
        value: Zeroizing::new(value.to_owned()),
    }
}

/// A new item with empty optional parts.
pub(crate) fn blank(name: &str, title: &str, category: Category, now_ms: i64) -> Item {
    Item {
        name: name.to_owned(),
        title: title.to_owned(),
        category,
        fields: Vec::new(),
        notes: Zeroizing::new(String::new()),
        tags: Vec::new(),
        favorite: false,
        targets: Vec::new(),
        sequence: None,
        created_ms: now_ms,
        modified_ms: now_ms,
        secret_changed_ms: None,
        trashed_ms: None,
        history: Vec::new(),
    }
}

/// Parse decrypted body bytes. A parse error reports only its position (G.2).
pub(crate) fn parse(plain: &[u8], now_ms: i64) -> Result<Parsed> {
    #[derive(Deserialize)]
    struct Probe {
        #[serde(default)]
        schema: Option<u64>,
    }
    let probe: Probe = serde_json::from_slice(plain).map_err(|error| position(&error))?;
    match probe.schema.unwrap_or(1) {
        0 | 1 => {
            let records: body_v1::Records =
                serde_json::from_slice(plain).map_err(|error| position(&error))?;
            Ok(Parsed {
                entries: records
                    .items
                    .into_iter()
                    .map(|record| from_v1(record, now_ms))
                    .collect(),
                schema: 1,
            })
        }
        SCHEMA => {
            let body: BodyIn = serde_json::from_slice(plain).map_err(|error| position(&error))?;
            Ok(Parsed {
                entries: body.records.into_iter().map(RecordIn::into_entry).collect(),
                schema: SCHEMA,
            })
        }
        _ => Err(Error::Newer),
    }
}

/// Encode entries as a version 2 body. The buffer is wiped when dropped.
pub(crate) fn encode(entries: &[Entry]) -> Result<Zeroizing<Vec<u8>>> {
    let body = BodyOut {
        schema: SCHEMA,
        items: [Guard {
            name: "~format",
            token: Needs {
                needs: "SweepLoom with vault format 2",
            },
        }],
        records: entries.iter().map(RecordOut::of).collect(),
    };
    serde_json::to_vec(&body)
        .map(Zeroizing::new)
        .map_err(|_| Error::Bad("vault body could not be encoded".to_owned()))
}

fn position(error: &serde_json::Error) -> Error {
    Error::BodyFormat {
        line: error.line(),
        column: error.column(),
    }
}

fn from_v1(mut record: body_v1::Record, now_ms: i64) -> Entry {
    let name = std::mem::take(&mut record.name);
    let mut item = blank(&name, &name, Category::Token, now_ms);
    if let Some(token) = record.token.as_mut() {
        item.fields
            .push(field("secret", "Secret", FieldKind::Secret, token));
        token.zeroize_now();
    } else if let Some(login) = record.login.as_mut() {
        item.category = Category::Login;
        item.fields.push(field(
            "username",
            "Username",
            FieldKind::Text,
            &login.username,
        ));
        item.fields.push(field(
            "password",
            "Password",
            FieldKind::Secret,
            &login.password,
        ));
        item.targets = std::mem::take(&mut login.targets);
        item.sequence = login.sequence.take();
    } else if let Some(key) = &record.passkey {
        item.category = Category::Passkey;
        item.title = format!("{} ({})", key.rp_id, key.user_name);
        item.fields = passkey_fields(key);
    }
    Entry {
        item,
        passkey: record.passkey.take(),
    }
}

/// Read-only public fields of a passkey.
pub(crate) fn passkey_fields(key: &StoredPasskey) -> Vec<Field> {
    vec![
        field("rp_id", "Site", FieldKind::Text, &key.rp_id),
        field("username", "User", FieldKind::Text, &key.user_name),
        field(
            "credential_id",
            "Credential id",
            FieldKind::Text,
            &key.credential_id,
        ),
        field(
            "public_key",
            "Public key",
            FieldKind::Text,
            &key.public_cose,
        ),
    ]
}

trait ZeroizeNow {
    fn zeroize_now(&mut self);
}

impl ZeroizeNow for String {
    fn zeroize_now(&mut self) {
        zeroize::Zeroize::zeroize(self);
    }
}

#[path = "body_wire.rs"]
mod wire;
