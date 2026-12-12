//! Cleaning of titles the window system hands out.

/// Longest title kept, in characters.
const MAX_TITLE: usize = 160;

/// Tab names carry a few hints that belong to the strip, not to the page.
const STRIP_SUFFIXES: &[&str] = &[
    " - Memory usage",
    " - Audio playing",
    " - Camera recording",
    " - Microphone recording",
    " - Sharing your screen",
    " - Tab crashed",
    " - Sleeping tab",
];

/// A tab name as a person reads it: one line, no strip hints, bounded.
#[must_use]
pub fn clean_tab_title(raw: &str) -> String {
    let mut title = raw.split_whitespace().collect::<Vec<_>>().join(" ");
    for suffix in STRIP_SUFFIXES {
        if let Some(at) = title.find(suffix) {
            title.truncate(at);
        }
    }
    let title = title.trim();
    if title.chars().count() > MAX_TITLE {
        let cut: String = title.chars().take(MAX_TITLE - 1).collect();
        return format!("{}\u{2026}", cut.trim_end());
    }
    title.to_owned()
}

/// Window titles of private browsing windows, whose contents are not shown.
#[must_use]
pub fn is_private_title(title: &str) -> bool {
    let lower = title.to_ascii_lowercase();
    ["inprivate", "incognito", "private browsing", "(private)"]
        .iter()
        .any(|mark| lower.contains(mark))
}
