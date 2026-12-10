//! Read-only export of the native Cleanup listing for the Disks screen's space classes.

use super::{NativeCleanup, PathBuf};

/// The verdict word a native item's status starts with, when it has one.
fn verdict_word(status: &str) -> Option<&'static str> {
    const WORDS: [&str; 10] = [
        "Suggested",
        "Safe",
        "Unused",
        "Review",
        "Stale",
        "Old",
        "Keep",
        "In use",
        "Protected",
        "Booted",
    ];
    let (word, _) = status.split_once(" · ")?;
    WORDS.into_iter().find(|candidate| *candidate == word)
}

impl NativeCleanup {
    /// Every listed item that has a file path, a size and a verdict word, as
    /// `(path, bytes, word)`. Words: Suggested, Safe, Unused (easy to delete);
    /// Review, Stale, Old (judge first); Keep, In use, Protected, Booted (leave alone).
    #[allow(dead_code)] // Read by the Disks space classification (package D3).
    pub(crate) fn verdict_paths(&self) -> Vec<(PathBuf, u64, &'static str)> {
        self.panes
            .values()
            .filter_map(|state| state.listing.as_ref())
            .flat_map(|listing| &listing.items)
            .filter_map(|item| {
                let word = verdict_word(&item.status)?;
                Some((item.path.clone()?, item.bytes?, word))
            })
            .collect()
    }
}

#[cfg(test)]
mod tests {
    use super::super::{Item, Kind, Listing, Pane};
    use super::*;

    fn item(id: &str, status: &str, path: Option<&str>, bytes: Option<u64>) -> Item {
        Item {
            id: id.to_owned(),
            name: id.to_owned(),
            kind: Kind::Cache,
            bytes,
            usage: None,
            status: status.to_owned(),
            scope: None,
            path: path.map(PathBuf::from),
            selected: false,
            enabled: true,
        }
    }

    #[test]
    fn only_items_with_path_size_and_verdict_are_exported() {
        let mut native = NativeCleanup::default();
        let items = vec![
            item("a", "Suggested · 90 days old", Some("/cache/a"), Some(10)),
            item("b", "Keep · in use", Some("/cache/b"), Some(20)),
            item("c", "Review · stale", None, Some(30)),
            item("d", "Review · stale", Some("/cache/d"), None),
            item("e", "no verdict here", Some("/cache/e"), Some(50)),
            item("f", "Booted · simulator", Some("/sim/f"), Some(60)),
        ];
        native.panes.get_mut(&Pane::Caches).unwrap().listing = Some(Listing {
            items,
            complete: true,
            ..Listing::default()
        });
        let mut got = native.verdict_paths();
        got.sort();
        assert_eq!(
            got,
            vec![
                (PathBuf::from("/cache/a"), 10, "Suggested"),
                (PathBuf::from("/cache/b"), 20, "Keep"),
                (PathBuf::from("/sim/f"), 60, "Booted"),
            ]
        );
    }

    #[test]
    fn an_unlisted_source_exports_nothing() {
        assert!(NativeCleanup::default().verdict_paths().is_empty());
        assert_eq!(verdict_word("Old · 2 years"), Some("Old"));
        assert_eq!(verdict_word("Weird · x"), None);
        assert_eq!(verdict_word("Safe"), None);
    }
}
