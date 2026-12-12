//! Search, filter and sort of the Items tab: pure functions over ItemSummary, tested without a window.

use std::collections::HashMap;

use sweeploom_vault::{Category, ItemSummary};

use super::parts::{CATEGORIES, category_plural};

#[cfg(test)]
#[path = "vault_view_tests.rs"]
mod tests;

/// Row height of the list.
pub(super) const ROW_H: f32 = 48.0;
/// Which items the list shows.
#[derive(Clone, Debug, PartialEq, Eq, Default)]
pub(crate) enum Filter {
    /// Everything but the trash.
    #[default]
    All,
    /// Favorites.
    Favorites,
    /// One category.
    Category(Category),
    /// Weak, reused or old.
    Attention,
    /// Trashed items.
    Trash,
    /// One tag.
    Tag(String),
}

/// How the list is ordered.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Default)]
pub(crate) enum Sort {
    /// Title A to Z.
    #[default]
    Title,
    /// Newest change first.
    Modified,
    /// Most recently used first.
    Used,
}

/// Search, filter, sort and the list's scroll.
#[derive(Default)]
pub(crate) struct View {
    pub(super) query: String,
    pub(super) filter: Filter,
    pub(super) sort: Sort,
    pub(super) scroll: f32,
    pub(super) scroll_to: Option<usize>,
    /// Rows the filter and the search leave.
    pub(super) matches: usize,
}

/// What the rail and the filter menu count.
#[derive(Default, Debug, PartialEq, Eq)]
pub(crate) struct Counts {
    pub all: usize,
    pub favorites: usize,
    pub attention: usize,
    pub trash: usize,
    pub per: [usize; 7],
}

/// Weak, reused or old.
#[must_use]
pub(crate) fn needs_attention(item: &ItemSummary) -> bool {
    item.health.weak || item.health.reused > 0 || item.health.old
}

/// Count the items for the rail.
#[must_use]
pub(crate) fn counts(items: &[ItemSummary]) -> Counts {
    let mut out = Counts::default();
    for item in items {
        if item.trashed {
            out.trash += 1;
            continue;
        }
        out.all += 1;
        out.favorites += usize::from(item.favorite);
        out.attention += usize::from(needs_attention(item));
        if let Some(slot) = CATEGORIES.iter().position(|cat| *cat == item.category) {
            out.per[slot] += 1;
        }
    }
    out
}

/// Every term must be found in the title, subtitle, tags, addresses or a non-secret value.
#[must_use]
pub(crate) fn matches_query(item: &ItemSummary, terms: &[String]) -> bool {
    if terms.is_empty() {
        return true;
    }
    let mut hay = format!("{} {} {}", item.title, item.subtitle, item.tags.join(" "));
    for url in &item.urls {
        hay.push(' ');
        hay.push_str(url);
    }
    for (_, value) in &item.non_secret {
        hay.push(' ');
        hay.push_str(value);
    }
    let hay = hay.to_lowercase();
    terms.iter().all(|term| hay.contains(term.as_str()))
}

fn in_filter(item: &ItemSummary, filter: &Filter) -> bool {
    match filter {
        Filter::Trash => item.trashed,
        _ if item.trashed => false,
        Filter::All => true,
        Filter::Favorites => item.favorite,
        Filter::Category(cat) => item.category == *cat,
        Filter::Attention => needs_attention(item),
        Filter::Tag(tag) => item.tags.iter().any(|have| have == tag),
    }
}

/// Indexes of the items to show, ordered.
#[must_use]
pub(crate) fn visible(
    items: &[ItemSummary],
    view: &View,
    usage: &HashMap<String, i64>,
) -> Vec<usize> {
    let terms: Vec<String> = view
        .query
        .split_whitespace()
        .map(str::to_lowercase)
        .collect();
    let mut shown: Vec<usize> = (0..items.len())
        .filter(|&index| {
            in_filter(&items[index], &view.filter) && matches_query(&items[index], &terms)
        })
        .collect();
    let used = |item: &ItemSummary| usage.get(&item.name).copied().unwrap_or(0);
    shown.sort_by(|&a, &b| {
        let (x, y) = (&items[a], &items[b]);
        let by_title = x.title.to_lowercase().cmp(&y.title.to_lowercase());
        match view.sort {
            Sort::Title => by_title,
            Sort::Modified => y.modified_ms.cmp(&x.modified_ms).then(by_title),
            Sort::Used => used(y).cmp(&used(x)).then(by_title),
        }
    });
    shown
}

/// The tags of live items, once each.
#[must_use]
pub(crate) fn tags(items: &[ItemSummary]) -> Vec<String> {
    let mut all: Vec<String> = items
        .iter()
        .filter(|item| !item.trashed)
        .flat_map(|item| item.tags.iter().cloned())
        .collect();
    all.sort_by_key(|tag| tag.to_lowercase());
    all.dedup();
    all
}

pub(super) fn filter_label(filter: &Filter, counts: &Counts) -> String {
    match filter {
        Filter::All => "All items".to_owned(),
        Filter::Favorites => "Favorites".to_owned(),
        Filter::Category(cat) => category_plural(*cat).to_owned(),
        Filter::Attention => format!("Needs attention ({})", counts.attention),
        Filter::Trash => format!("Trash ({})", counts.trash),
        Filter::Tag(tag) => format!("Tag: {tag}"),
    }
}

/// Where to scroll so row `index` is fully visible; unchanged when it already is.
#[must_use]
pub(super) fn scroll_target(index: usize, offset: f32, height: f32) -> f32 {
    let top = index as f32 * ROW_H;
    if top < offset {
        top
    } else if top + ROW_H > offset + height {
        top + ROW_H - height
    } else {
        offset
    }
}
