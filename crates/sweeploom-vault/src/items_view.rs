//! Item → summary: no secret values, only field metadata and the plain fields.

use super::util;
use crate::items::{Category, FieldKind, FieldMeta, Health, Item, ItemSummary};

/// Kinds whose values a summary may carry.
fn is_plain(kind: FieldKind) -> bool {
    matches!(
        kind,
        FieldKind::Text | FieldKind::Url | FieldKind::Email | FieldKind::Phone | FieldKind::Date
    )
}

pub(super) fn summary(item: &Item, health: Health) -> ItemSummary {
    let urls: Vec<String> = item
        .fields
        .iter()
        .filter(|one| one.kind == FieldKind::Url && !one.value.trim().is_empty())
        .map(|one| one.value.trim().to_owned())
        .collect();
    ItemSummary {
        name: item.name.clone(),
        title: item.title.clone(),
        category: item.category,
        subtitle: subtitle(item, &urls),
        tags: item.tags.clone(),
        favorite: item.favorite,
        modified_ms: item.modified_ms,
        trashed: item.trashed_ms.is_some(),
        has_totp: item
            .fields
            .iter()
            .any(|one| one.kind == FieldKind::Totp && !one.value.trim().is_empty()),
        urls,
        fields: item
            .fields
            .iter()
            .map(|one| FieldMeta {
                id: one.id.clone(),
                label: one.label.clone(),
                kind: one.kind,
                len: one.value.chars().count(),
            })
            .collect(),
        non_secret: item
            .fields
            .iter()
            .filter(|one| is_plain(one.kind))
            .map(|one| (one.id.clone(), one.value.to_string()))
            .collect(),
        targets: item.targets.clone(),
        sequence: item.sequence.clone(),
        health,
    }
}

/// Username, host of the first URL, `•••• 4242`, relying party, or empty.
fn subtitle(item: &Item, urls: &[String]) -> String {
    match item.category {
        Category::Login => {
            let user = util::value(item, "username").unwrap_or_default().trim();
            if user.is_empty() {
                urls.first()
                    .map(|url| util::host_of(url))
                    .unwrap_or_default()
            } else {
                user.to_owned()
            }
        }
        Category::Card => {
            let digits: Vec<char> = util::value(item, "number")
                .unwrap_or_default()
                .chars()
                .filter(char::is_ascii_digit)
                .collect();
            if digits.len() >= 4 {
                let last: String = digits[digits.len() - 4..].iter().collect();
                format!("•••• {last}")
            } else {
                String::new()
            }
        }
        Category::Passkey => util::value(item, "rp_id").unwrap_or_default().to_owned(),
        _ => String::new(),
    }
}
