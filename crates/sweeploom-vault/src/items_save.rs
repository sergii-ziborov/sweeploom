//! `save_item`: validate a draft, then create or update under the write lock.

use std::path::Path;

use zeroize::Zeroizing;

use super::util;
use crate::items::{Category, Field, FieldKind, Item, ItemDraft, Saved};
use crate::login::{clean_sequence, clean_targets};
use crate::store::body_v2::{Entry, blank};
use crate::store::{self, Dek};
use crate::{Error, Result};

const MAX_FIELDS: usize = 64;
const MAX_TAGS: usize = 16;
const MAX_TAG: usize = 32;
const MAX_LABEL: usize = 64;
const MAX_VALUE: usize = 4 * 1024;
const MAX_NOTE: usize = 64 * 1024;

/// A validated draft. `keep` fields still have empty values here.
struct Clean {
    title: String,
    fields: Vec<Field>,
    tags: Vec<String>,
    targets: Vec<String>,
    sequence: Option<String>,
}

pub(super) fn save(folder: &Path, dek: &Dek, draft: &ItemDraft, now_ms: i64) -> Result<Saved> {
    let clean = validate(draft)?;
    let mut name = String::new();
    let migrated = store::mutate(folder, dek, |entries| {
        name = match &draft.name {
            None => create(entries, draft, clean, now_ms)?,
            Some(existing) => update(entries, existing, draft, clean, now_ms)?,
        };
        Ok(())
    })?;
    Ok(Saved { name, migrated })
}

fn create(entries: &mut Vec<Entry>, draft: &ItemDraft, clean: Clean, now: i64) -> Result<String> {
    if draft.category == Category::Passkey {
        return Err(Error::Bad(
            "passkeys are created by SweepLoom MCP tools".to_owned(),
        ));
    }
    if !draft.keep.is_empty() {
        return Err(Error::Bad(
            "a new item has no stored fields to keep".to_owned(),
        ));
    }
    let name = util::unique_name(entries, &clean.title);
    let mut item = blank(&name, &clean.title, draft.category, now);
    fill(&mut item, draft, clean);
    if util::main_secret(&item).is_some() {
        item.secret_changed_ms = Some(now);
    }
    entries.push(Entry {
        item,
        passkey: None,
    });
    Ok(name)
}

fn update(
    entries: &mut [Entry],
    name: &str,
    draft: &ItemDraft,
    mut clean: Clean,
    now: i64,
) -> Result<String> {
    let entry = entries
        .iter_mut()
        .find(|entry| entry.item.name == name)
        .ok_or_else(|| Error::Unknown(name.to_owned()))?;
    if draft
        .base_modified_ms
        .is_some_and(|base| base != entry.item.modified_ms)
    {
        return Err(Error::Changed);
    }
    let passkey = entry.passkey.is_some() || entry.item.category == Category::Passkey;
    if passkey != (draft.category == Category::Passkey) {
        return Err(Error::Bad("a passkey stays a passkey".to_owned()));
    }
    if passkey {
        clean.fields = entry.item.fields.clone();
    } else {
        for one in &mut clean.fields {
            if draft.keep.contains(&one.id) {
                let stored = util::value(&entry.item, &one.id).ok_or_else(|| {
                    Error::Bad(format!("field {} has no stored value to keep", one.id))
                })?;
                one.value = Zeroizing::new(stored.to_owned());
            }
        }
    }
    let old = util::main_secret(&entry.item);
    fill(&mut entry.item, draft, clean);
    util::note_secret_change(&mut entry.item, old.as_ref().map(|text| text.as_str()), now);
    entry.item.modified_ms = now;
    Ok(name.to_owned())
}

fn fill(item: &mut Item, draft: &ItemDraft, clean: Clean) {
    item.title = clean.title;
    item.category = draft.category;
    item.fields = clean.fields;
    item.notes = draft.notes.clone();
    item.tags = clean.tags;
    item.favorite = draft.favorite;
    item.targets = clean.targets;
    item.sequence = clean.sequence;
}

fn validate(draft: &ItemDraft) -> Result<Clean> {
    let bad = |text: &str| Err(Error::Bad(text.to_owned()));
    let title = draft.title.trim().to_owned();
    if title.is_empty() || title.chars().count() > 200 {
        return bad("title must be 1-200 characters");
    }
    if draft.fields.len() > MAX_FIELDS {
        return bad("an item has at most 64 fields");
    }
    if draft.notes.len() > MAX_NOTE {
        return bad("notes are limited to 64 KiB");
    }
    let mut fields: Vec<Field> = Vec::with_capacity(draft.fields.len());
    for one in &draft.fields {
        let id_ok = !one.id.is_empty()
            && one.id.len() <= 32
            && one
                .id
                .chars()
                .all(|ch| ch.is_ascii_lowercase() || ch.is_ascii_digit() || ch == '_');
        if !id_ok || fields.iter().any(|seen| seen.id == one.id) {
            return Err(Error::Bad(format!("field id {} is not usable", one.id)));
        }
        let kept = draft.keep.contains(&one.id);
        check_value(one, kept)?;
        let label = one.label.trim();
        fields.push(Field {
            id: one.id.clone(),
            label: if label.is_empty() {
                one.id.clone()
            } else {
                label.chars().take(MAX_LABEL).collect()
            },
            kind: one.kind,
            value: if kept {
                Zeroizing::new(String::new())
            } else {
                one.value.clone()
            },
        });
    }
    let login = draft.category == Category::Login;
    Ok(Clean {
        title,
        fields,
        tags: clean_tags(&draft.tags)?,
        targets: if login {
            clean_targets(&draft.targets)?
        } else {
            Vec::new()
        },
        sequence: if login {
            clean_sequence(draft.sequence.as_deref())?
        } else {
            None
        },
    })
}

fn check_value(one: &Field, kept: bool) -> Result<()> {
    if kept {
        return Ok(());
    }
    let limit = if one.kind == FieldKind::Note {
        MAX_NOTE
    } else {
        MAX_VALUE
    };
    if one.value.len() > limit {
        return Err(Error::Bad(format!("field {} is too long", one.id)));
    }
    if one.kind == FieldKind::Totp
        && !one.value.trim().is_empty()
        && crate::totp::parse_totp(&one.value).is_err()
    {
        return Err(Error::Bad(format!(
            "field {} is not an otpauth:// address or a Base32 secret",
            one.id
        )));
    }
    Ok(())
}

pub(crate) fn clean_tags(raw: &[String]) -> Result<Vec<String>> {
    let mut out: Vec<String> = Vec::new();
    for tag in raw
        .iter()
        .map(|tag| tag.trim())
        .filter(|tag| !tag.is_empty())
    {
        if tag.chars().count() > MAX_TAG {
            return Err(Error::Bad("a tag has at most 32 characters".to_owned()));
        }
        if !out
            .iter()
            .any(|seen| seen.to_lowercase() == tag.to_lowercase())
        {
            out.push(tag.to_owned());
        }
    }
    if out.len() > MAX_TAGS {
        return Err(Error::Bad("an item has at most 16 tags".to_owned()));
    }
    Ok(out)
}
