//! Pure Quick fill helpers: rank logins against a window, search them, and
//! find the URL of the browser tab in front.

use std::path::Path;
use std::time::{SystemTime, UNIX_EPOCH};

use sweeploom_autofill::{Target, Window, is_browser, match_score, suggest_rule};
use sweeploom_browser::{CompanionTabs, StoredCompanion, TabSnapshot};
use sweeploom_vault::LoginView;

#[cfg(test)]
#[path = "quick_fill_match_tests.rs"]
mod tests;

/// A login with how well its rules match the captured window. `0` is no match.
pub(crate) struct Ranked {
    pub login: LoginView,
    pub score: u32,
}

/// What the picker calls a login. Vault 2 items have a free-text title; until the vault crate's
/// `LoginView` carries it, the item's name stands in (one line to change, nothing else reads it).
#[must_use]
pub(crate) fn title_of(login: &LoginView) -> &str {
    &login.name
}

/// Best match first, then by title. Without a target every score is `0`.
pub(crate) fn rank(views: Vec<LoginView>, target: Option<&Target>) -> Vec<Ranked> {
    let mut ranked: Vec<Ranked> = views
        .into_iter()
        .map(|login| {
            let score = target.map_or(0, |target| match_score(&login.targets, target));
            Ranked { login, score }
        })
        .collect();
    ranked.sort_by(|a, b| {
        b.score
            .cmp(&a.score)
            .then_with(|| {
                title_of(&a.login)
                    .to_lowercase()
                    .cmp(&title_of(&b.login).to_lowercase())
            })
            .then_with(|| a.login.name.cmp(&b.login.name))
    });
    ranked
}

/// The only login that matches, when exactly one does.
pub(crate) fn single_match(items: &[Ranked]) -> Option<&Ranked> {
    let mut hits = items.iter().filter(|item| item.score > 0);
    let first = hits.next()?;
    hits.next().is_none().then_some(first)
}

/// Indexes of the items whose name, username or rules contain every search word.
pub(crate) fn visible(items: &[Ranked], query: &str) -> Vec<usize> {
    let words: Vec<String> = query.split_whitespace().map(str::to_lowercase).collect();
    items
        .iter()
        .enumerate()
        .filter(|(_, item)| {
            let hay = format!(
                "{} {} {} {}",
                title_of(&item.login),
                item.login.name,
                item.login.username,
                item.login.targets.join(" ")
            )
            .to_lowercase();
            words.iter().all(|word| hay.contains(word))
        })
        .map(|(index, _)| index)
        .collect()
}

/// The tab the browser window shows. The window title starts with the tab
/// title; the active tab wins a tie, then the longer title. No title match
/// means no tab: the active tab is never guessed, it may be another window.
pub(crate) fn tab_match<'a>(
    window_title: &str,
    tabs: &'a CompanionTabs,
) -> Option<&'a TabSnapshot> {
    let active = tabs.active_tab_id;
    tabs.tabs
        .iter()
        .filter(|tab| !tab.title.is_empty() && window_title.starts_with(&tab.title))
        .max_by_key(|tab| (Some(tab.tab_id) == active, tab.title.len()))
}

/// A snapshot this young may vouch for a fill without asking.
const DIRECT_MS: u64 = 90_000;

/// What the rules are matched against, and whether it may be filled at once.
pub(crate) struct Resolved {
    pub target: Target,
    /// True when nothing about the target is a guess. A browser tab is only
    /// trusted when a fresh snapshot lists it as the active tab: a page sets
    /// its own title, and the snapshot may belong to another window.
    pub direct: bool,
}

/// Resolve a window. Only a fresh companion snapshot gives a browser URL.
pub(crate) fn target_from(
    window: &Window,
    snapshot: Option<&StoredCompanion>,
    now_ms: u64,
) -> Resolved {
    let browser = is_browser(&window.exe);
    let found = snapshot
        .filter(|_| browser)
        .filter(|snapshot| snapshot.is_fresh(now_ms))
        .and_then(|snapshot| tab_match(&window.title, &snapshot.tabs).map(|tab| (snapshot, tab)));
    let url = found
        .map(|(_, tab)| tab.url.clone())
        .filter(|url| !url.is_empty());
    let direct = !browser
        || found.is_some_and(|(snapshot, tab)| {
            url.is_some()
                && Some(tab.tab_id) == snapshot.tabs.active_tab_id
                && now_ms.saturating_sub(snapshot.written_unix_ms) <= DIRECT_MS
        });
    Resolved {
        target: Target {
            exe: window.exe.clone(),
            title: window.title.clone(),
            url,
        },
        direct,
    }
}

/// Read the companion snapshot from app data, only when the window is a browser.
pub(crate) fn target_of(window: &Window, app_data: &Path) -> Resolved {
    let snapshot = if is_browser(&window.exe) {
        sweeploom_browser::load_snapshot(app_data).ok().flatten()
    } else {
        None
    };
    let now_ms = SystemTime::now()
        .duration_since(UNIX_EPOCH)
        .map_or(0, |elapsed| elapsed.as_millis() as u64);
    target_from(window, snapshot.as_ref(), now_ms)
}

/// Whether a login that matched with `score` may be typed without asking.
/// In a browser only a host rule counts: titles and program names are
/// shared by every page.
pub(crate) fn fill_directly(window: &Window, score: u32) -> bool {
    !is_browser(&window.exe) || score >= HOST_SCORE
}

/// Lowest score a host rule gives.
const HOST_SCORE: u32 = 350;

/// The rule "Remember for" offers. A browser is never remembered as a whole:
/// every page in it would then match.
pub(crate) fn remember_rule(target: &Target) -> Option<String> {
    if target.host().is_none() && is_browser(&target.exe) {
        return None;
    }
    Some(suggest_rule(target))
}
