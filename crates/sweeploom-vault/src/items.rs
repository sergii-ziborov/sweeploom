//! Vault 2 item types: a category plus typed fields, 1Password style. Frozen contract
//! (Vault P0). Package A1 implements the operations in `items_ops`.
//!
//! Secret values are `Zeroizing` and never appear in `Debug` output or summaries.

use std::fmt;

use serde::{Deserialize, Serialize};
use zeroize::Zeroizing;

/// What an item is.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum Category {
    /// A sign-in: username, password, websites, one-time code.
    Login,
    /// A password on its own (Wi-Fi, disk PIN).
    Password,
    /// An API token.
    Token,
    /// A software passkey.
    Passkey,
    /// A secure note.
    Note,
    /// A payment card (template only, no autofill).
    Card,
    /// An identity (template only, no autofill).
    Identity,
}

/// How a field is drawn and treated.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum FieldKind {
    /// Plain text.
    Text,
    /// A secret, hidden until revealed.
    Secret,
    /// A web address.
    Url,
    /// An email address.
    Email,
    /// A phone number.
    Phone,
    /// A date.
    Date,
    /// A month and year such as 12/29.
    MonthYear,
    /// A one-time code seed (`otpauth://` or Base32). Secret.
    Totp,
    /// Multi-line text. Secret on a Secure note.
    Note,
}

impl FieldKind {
    /// Values of this kind never appear in summaries or logs. (A `Note` field on a Secure
    /// note is also secret; the category decides that.)
    #[must_use]
    pub const fn is_secret(self) -> bool {
        matches!(self, Self::Secret | Self::Totp)
    }
}

/// One typed field of an item.
#[derive(Clone)]
pub struct Field {
    /// Stable id: `username`, `password`, `url`, `totp`, `secret`, `number`, `cvc`, `pin`,
    /// `note` for template fields; 8 hex characters for custom ones.
    pub id: String,
    /// Label, at most 64 characters.
    pub label: String,
    /// Kind.
    pub kind: FieldKind,
    /// Value: at most 64 KiB for a note, 4 KiB otherwise.
    pub value: Zeroizing<String>,
}

impl fmt::Debug for Field {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        let mut shown = f.debug_struct("Field");
        shown.field("id", &self.id).field("kind", &self.kind);
        if self.kind.is_secret() || self.kind == FieldKind::Note {
            shown.field(
                "value",
                &format_args!("<{} chars>", self.value.chars().count()),
            );
        } else {
            shown.field("value", &*self.value);
        }
        shown.finish()
    }
}

/// A replaced value of an item's main secret.
#[derive(Clone)]
pub struct PastSecret {
    /// The old value.
    pub value: Zeroizing<String>,
    /// When it was replaced, in unix milliseconds.
    pub replaced_ms: i64,
}

impl fmt::Debug for PastSecret {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.debug_struct("PastSecret")
            .field("replaced_ms", &self.replaced_ms)
            .finish_non_exhaustive()
    }
}

/// A full item, secrets included. Only workers hold one.
#[derive(Clone)]
pub struct Item {
    /// Id: 1-64 of `[A-Za-z0-9._-]`, unique, immutable.
    pub name: String,
    /// Title: 1-200 characters, any Unicode.
    pub title: String,
    /// Category.
    pub category: Category,
    /// Fields, at most 64.
    pub fields: Vec<Field>,
    /// Notes, at most 64 KiB.
    pub notes: Zeroizing<String>,
    /// Tags: at most 16, each at most 32 characters.
    pub tags: Vec<String>,
    /// Marked as a favorite.
    pub favorite: bool,
    /// Quick Fill rules (Login only).
    pub targets: Vec<String>,
    /// Quick Fill recipe (Login only).
    pub sequence: Option<String>,
    /// Created, unix milliseconds.
    pub created_ms: i64,
    /// Last changed, unix milliseconds.
    pub modified_ms: i64,
    /// When the main secret last changed. `None` means unknown (migrated items).
    pub secret_changed_ms: Option<i64>,
    /// When it was moved to the trash.
    pub trashed_ms: Option<i64>,
    /// Replaced values of the main secret, newest first, at most 5.
    pub history: Vec<PastSecret>,
}

impl fmt::Debug for Item {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.debug_struct("Item")
            .field("name", &self.name)
            .field("category", &self.category)
            .field("fields", &self.fields)
            .field(
                "notes",
                &format_args!("<{} chars>", self.notes.chars().count()),
            )
            .finish_non_exhaustive()
    }
}

/// An item without secrets, for lists, search and the tray. Never sent to MCP.
#[derive(Clone, Debug, PartialEq, Eq, Serialize)]
pub struct ItemSummary {
    /// Id.
    pub name: String,
    /// Title.
    pub title: String,
    /// Category.
    pub category: Category,
    /// Username, host of the first URL, `•••• 4242`, relying party, or empty.
    pub subtitle: String,
    /// Tags.
    pub tags: Vec<String>,
    /// Favorite.
    pub favorite: bool,
    /// Last changed, unix milliseconds.
    pub modified_ms: i64,
    /// In the trash.
    pub trashed: bool,
    /// Has a one-time code.
    pub has_totp: bool,
    /// Website addresses.
    pub urls: Vec<String>,
    /// Field ids, labels, kinds and secret lengths. No values.
    pub fields: Vec<FieldMeta>,
    /// `(field id, value)` for Text, Url, Email, Phone and Date fields only.
    pub non_secret: Vec<(String, String)>,
    /// Quick Fill rules.
    pub targets: Vec<String>,
    /// Quick Fill recipe.
    pub sequence: Option<String>,
    /// Weak, reused and old flags.
    pub health: Health,
}

/// A field without its value.
#[derive(Clone, Debug, PartialEq, Eq, Serialize)]
pub struct FieldMeta {
    /// Field id.
    pub id: String,
    /// Label.
    pub label: String,
    /// Kind.
    pub kind: FieldKind,
    /// Length of the value in characters.
    pub len: usize,
}

/// Password health of one item.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, Serialize)]
pub struct Health {
    /// Score of 0 or 1.
    pub weak: bool,
    /// How many other items share the main secret.
    pub reused: u16,
    /// Older than the warning age.
    pub old: bool,
}

/// What the editor sends back. `name: None` makes a new item.
pub struct ItemDraft {
    /// The item to change, or `None` for a new one.
    pub name: Option<String>,
    /// Title.
    pub title: String,
    /// Category.
    pub category: Category,
    /// Fields. A secret listed in `keep` carries no value.
    pub fields: Vec<Field>,
    /// Notes.
    pub notes: Zeroizing<String>,
    /// Tags.
    pub tags: Vec<String>,
    /// Favorite.
    pub favorite: bool,
    /// Quick Fill rules.
    pub targets: Vec<String>,
    /// Quick Fill recipe.
    pub sequence: Option<String>,
    /// `modified_ms` the editor started from, for optimistic concurrency. `None` for a new item.
    pub base_modified_ms: Option<i64>,
    /// Field ids whose secret is unchanged (the editor never had it).
    pub keep: Vec<String>,
}

impl fmt::Debug for ItemDraft {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.debug_struct("ItemDraft")
            .field("name", &self.name)
            .field("category", &self.category)
            .field("fields", &self.fields)
            .finish_non_exhaustive()
    }
}

/// Result of a save.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Saved {
    /// The item's id.
    pub name: String,
    /// `Some(backup)` the first time this build upgraded a version 1 file.
    pub migrated: Option<std::path::PathBuf>,
}

#[cfg(test)]
#[path = "items_tests.rs"]
mod tests;
