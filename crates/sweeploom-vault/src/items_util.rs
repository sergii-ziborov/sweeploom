//! Small item helpers shared by the item operations, the login shims and the import.

use zeroize::Zeroizing;

use crate::crypto;
use crate::items::{FieldKind, Item, PastSecret};
use crate::store::body_v2::{self, Entry};

/// Replaced secrets kept per item.
pub(crate) const HISTORY: usize = 5;

/// The value of field `id`.
pub(crate) fn value<'a>(item: &'a Item, id: &str) -> Option<&'a str> {
    item.fields
        .iter()
        .find(|one| one.id == id)
        .map(|one| one.value.as_str())
}

/// Set field `id`, adding it with `label` and `kind` when missing.
pub(crate) fn set_value(item: &mut Item, id: &str, label: &str, kind: FieldKind, text: &str) {
    if let Some(one) = item.fields.iter_mut().find(|one| one.id == id) {
        one.value = Zeroizing::new(text.to_owned());
    } else {
        item.fields.push(body_v2::field(id, label, kind, text));
    }
}

/// Record a change of the main secret from `old` to the value now in `item`.
pub(crate) fn note_secret_change(item: &mut Item, old: Option<&str>, now_ms: i64) {
    let Some(id) = body_v2::main_secret_id(item.category) else {
        return;
    };
    let new = value(item, id).unwrap_or_default();
    let old = old.unwrap_or_default();
    if old == new {
        return;
    }
    if !old.is_empty() {
        item.history.insert(
            0,
            PastSecret {
                value: Zeroizing::new(old.to_owned()),
                replaced_ms: now_ms,
            },
        );
        item.history.truncate(HISTORY);
    }
    item.secret_changed_ms = Some(now_ms);
}

/// The main secret of an item, owned and wiped on drop.
pub(crate) fn main_secret(item: &Item) -> Option<Zeroizing<String>> {
    let id = body_v2::main_secret_id(item.category)?;
    value(item, id)
        .filter(|text| !text.is_empty())
        .map(|text| Zeroizing::new(text.to_owned()))
}

/// Lower-case host of a web address: no scheme, user, port, path or query.
pub(crate) fn host_of(url: &str) -> String {
    let text = url.trim();
    let rest = text.split_once("://").map_or(text, |(_, rest)| rest);
    let authority = rest.split(['/', '?', '#']).next().unwrap_or_default();
    let host = authority.rsplit('@').next().unwrap_or_default();
    let host = if let Some(inner) = host.strip_prefix('[') {
        inner.split(']').next().unwrap_or_default()
    } else {
        host.split(':').next().unwrap_or_default()
    };
    host.trim_end_matches('.').to_lowercase()
}

/// `slug(title)`: lower-case ASCII letters and digits, other runs become `-`, at most 48.
/// Empty (a title in another script) becomes `item-` and 6 random hex characters.
pub(crate) fn slug(title: &str) -> String {
    let mut out = String::new();
    for ch in title.chars() {
        if ch.is_ascii_alphanumeric() {
            out.push(ch.to_ascii_lowercase());
        } else if !out.ends_with('-') {
            out.push('-');
        }
    }
    let mut out: String = out.trim_matches('-').chars().take(48).collect();
    while out.ends_with('-') {
        out.pop();
    }
    if out.is_empty() {
        format!("item-{}", crypto::hex_encode(&crypto::random(3)))
    } else {
        out
    }
}

/// A name for `title` that no entry uses: `slug`, then `slug-2`, `slug-3` …
pub(crate) fn unique_name(entries: &[Entry], title: &str) -> String {
    let base = slug(title);
    let taken = |name: &str| entries.iter().any(|entry| entry.item.name == name);
    if !taken(&base) {
        return base;
    }
    (2..)
        .map(|n| format!("{base}-{n}"))
        .find(|name| !taken(name))
        .unwrap_or(base)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn slugs_are_ascii_and_bounded() {
        assert_eq!(slug("GitHub (work)"), "github-work");
        assert_eq!(slug("  --Hello,  World!! "), "hello-world");
        let cyrillic = slug("Почта");
        assert!(
            cyrillic.starts_with("item-") && cyrillic.len() == 11,
            "{cyrillic}"
        );
        assert!(slug(&"ab ".repeat(40)).len() <= 48);
        assert!(!slug(&"ab ".repeat(40)).ends_with('-'));
    }

    #[test]
    fn collisions_get_a_number() {
        let entry = |name: &str| Entry {
            item: body_v2::blank(name, name, crate::items::Category::Login, 1),
            passkey: None,
        };
        let entries = vec![entry("github"), entry("github-2")];
        assert_eq!(unique_name(&entries, "GitHub"), "github-3");
        assert_eq!(unique_name(&entries, "Gitlab"), "gitlab");
    }

    #[test]
    fn hosts_drop_everything_but_the_name() {
        assert_eq!(
            host_of("https://User:pw@GitHub.com:443/login?x=1"),
            "github.com"
        );
        assert_eq!(host_of("github.com/path"), "github.com");
        assert_eq!(host_of("http://192.168.1.1"), "192.168.1.1");
        assert_eq!(host_of("http://[::1]:8080/"), "::1");
        assert_eq!(host_of(""), "");
    }
}
