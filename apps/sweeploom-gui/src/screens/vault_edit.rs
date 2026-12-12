//! Edit mode (A.8): the form state, the draft it sends, and the pane around the field list.
//!
//! A stored secret is not loaded into the form unless the person clicks the eye or Change.
//! Unchanged secrets go back as `keep` ids, so the editor never has to hold them.

use sweeploom_vault::{Category, Field, FieldKind, FieldMeta, ItemDraft, ItemSummary};
use zeroize::Zeroizing;

use super::logins::Recipe;

/// One field of the form.
pub(crate) struct FormField {
    pub(super) id: String,
    pub(super) label: String,
    pub(super) kind: FieldKind,
    pub(super) value: Zeroizing<String>,
    /// A value is stored in the vault that the form has not loaded.
    pub(super) stored: bool,
    /// The value is in the form's memory.
    pub(super) loaded: bool,
    /// The person changed it (or generated one).
    pub(super) changed: bool,
    /// The eye is on: the value is drawn.
    pub(super) eye: bool,
    /// Added with "+ Add field".
    pub(super) custom: bool,
}

/// The edit form of one item, or of a new one.
pub(crate) struct Form {
    pub(super) name: Option<String>,
    pub(super) category: Category,
    pub(super) title: String,
    pub(super) fields: Vec<FormField>,
    pub(super) notes: Zeroizing<String>,
    /// The notes of an existing item have not arrived yet: Save waits.
    pub(super) notes_pending: bool,
    pub(super) tags: Vec<String>,
    pub(super) tag_input: String,
    pub(super) favorite: bool,
    pub(super) targets: Vec<String>,
    pub(super) target_input: String,
    pub(super) target_error: Option<&'static str>,
    pub(super) recipe: Recipe,
    /// A typing recipe the boxes cannot show: kept until Reset.
    pub(super) custom_recipe: Option<String>,
    pub(super) base_modified_ms: Option<i64>,
    pub(super) error: Option<String>,
    pub(super) saving: bool,
    pub(super) touched: bool,
    /// `Some(None)` asks "Discard changes?"; `Some(Some(name))` then selects that item.
    pub(super) discard_prompt: Option<Option<String>>,
    pub(super) want_gen: Option<String>,
    pub(super) focus_totp: bool,
}

/// The template fields of a category (A.1).
#[must_use]
pub(crate) fn template(category: Category) -> Vec<FormField> {
    let spec: &[(&str, &str, FieldKind)] = match category {
        Category::Login => &[
            ("username", "Username", FieldKind::Text),
            ("password", "Password", FieldKind::Secret),
            ("url", "Website", FieldKind::Url),
            ("totp", "One-time code", FieldKind::Totp),
        ],
        Category::Password => &[("password", "Password", FieldKind::Secret)],
        Category::Token => &[
            ("secret", "Secret", FieldKind::Secret),
            ("expires", "Expires", FieldKind::Date),
        ],
        Category::Passkey => &[],
        Category::Note => &[("note", "Note", FieldKind::Note)],
        Category::Card => &[
            ("holder", "Cardholder", FieldKind::Text),
            ("number", "Number", FieldKind::Secret),
            ("expiry", "Expiry", FieldKind::MonthYear),
            ("cvc", "CVC", FieldKind::Secret),
            ("pin", "PIN", FieldKind::Secret),
        ],
        Category::Identity => &[
            ("name", "Name", FieldKind::Text),
            ("email", "Email", FieldKind::Email),
            ("phone", "Phone", FieldKind::Phone),
            ("address", "Address", FieldKind::Note),
            ("dob", "Date of birth", FieldKind::Date),
        ],
    };
    spec.iter()
        .map(|(id, label, kind)| blank(id, label, *kind))
        .collect()
}

/// An empty field in the form.
pub(crate) fn blank(id: &str, label: &str, kind: FieldKind) -> FormField {
    FormField {
        id: id.to_owned(),
        label: label.to_owned(),
        kind,
        value: Zeroizing::default(),
        stored: false,
        loaded: true,
        changed: false,
        eye: false,
        custom: false,
    }
}

impl Form {
    /// A form for a new item.
    pub(crate) fn new(category: Category) -> Self {
        Self {
            name: None,
            category,
            title: String::new(),
            fields: template(category),
            notes: Zeroizing::default(),
            notes_pending: false,
            tags: Vec::new(),
            tag_input: String::new(),
            favorite: false,
            targets: Vec::new(),
            target_input: String::new(),
            target_error: None,
            recipe: Recipe::default(),
            custom_recipe: None,
            base_modified_ms: None,
            error: None,
            saving: false,
            touched: false,
            discard_prompt: None,
            want_gen: None,
            focus_totp: false,
        }
    }

    /// A form for an existing item, built from its summary. Secrets stay on disk.
    pub(crate) fn of(item: &ItemSummary) -> Self {
        let mut form = Self::new(item.category);
        form.name = Some(item.name.clone());
        form.title = item.title.clone();
        form.favorite = item.favorite;
        form.tags = item.tags.clone();
        form.targets = item.targets.clone();
        form.recipe = Recipe::parse(item.sequence.as_deref()).unwrap_or_default();
        form.custom_recipe = item
            .sequence
            .clone()
            .filter(|_| Recipe::parse(item.sequence.as_deref()).is_none());
        form.base_modified_ms = Some(item.modified_ms);
        form.notes_pending = true;
        form.fields = item
            .fields
            .iter()
            .map(|meta| field_of(item, meta))
            .collect();
        form
    }

    /// The person has something to lose.
    pub(crate) fn dirty(&self) -> bool {
        self.touched
            || (self.name.is_none()
                && (!self.title.is_empty() || self.fields.iter().any(|f| !f.value.is_empty())))
    }

    /// How many secret inputs have their eye on (they count as secrets on screen).
    pub(crate) fn eyes_on(&self) -> usize {
        self.fields
            .iter()
            .filter(|f| f.eye && f.loaded && !f.value.is_empty())
            .count()
    }

    /// The draft to save, or what is wrong with the form.
    pub(crate) fn draft(&self) -> Result<ItemDraft, &'static str> {
        let title = self.title.trim();
        if title.is_empty() {
            return Err("Give the item a title.");
        }
        if title.chars().count() > 200 {
            return Err("The title is longer than 200 characters.");
        }
        if self.fields.len() > 64 || self.tags.len() > 16 {
            return Err("Too many fields or tags.");
        }
        let mut keep = Vec::new();
        let mut fields = Vec::new();
        for field in &self.fields {
            if field.custom && field.label.trim().is_empty() && field.value.is_empty() {
                continue;
            }
            let limit = if field.kind == FieldKind::Note {
                65_536
            } else {
                4096
            };
            if field.value.len() > limit {
                return Err("A value is too long.");
            }
            let unchanged = field.stored && !field.changed;
            if unchanged {
                keep.push(field.id.clone());
            }
            fields.push(Field {
                id: field.id.clone(),
                label: field.label.clone(),
                kind: field.kind,
                value: if unchanged {
                    Zeroizing::default()
                } else {
                    field.value.clone()
                },
            });
        }
        let login = self.category == Category::Login;
        Ok(ItemDraft {
            name: self.name.clone(),
            title: title.to_owned(),
            category: self.category,
            fields,
            notes: self.notes.clone(),
            tags: self.tags.clone(),
            favorite: self.favorite,
            targets: if login {
                self.targets.clone()
            } else {
                Vec::new()
            },
            sequence: if login {
                self.custom_recipe.clone().or_else(|| self.recipe.build())
            } else {
                None
            },
            base_modified_ms: self.base_modified_ms,
            keep,
        })
    }
}

fn field_of(item: &ItemSummary, meta: &FieldMeta) -> FormField {
    let plain = item
        .non_secret
        .iter()
        .find(|(id, _)| *id == meta.id)
        .map(|(_, v)| v.clone());
    let mut field = blank(&meta.id, &meta.label, meta.kind);
    field.custom = !super::edit::template(item.category)
        .iter()
        .any(|t| t.id == meta.id);
    match plain {
        Some(value) => field.value = Zeroizing::new(value),
        None => {
            field.stored = true;
            field.loaded = false;
        }
    }
    field
}

#[cfg(test)]
#[path = "vault_edit_tests.rs"]
mod tests;
