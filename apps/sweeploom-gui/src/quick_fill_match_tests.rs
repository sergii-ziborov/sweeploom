//! Tests for ranking, search and browser tab lookup.

use sweeploom_autofill::{Target, Window};
use sweeploom_browser::{CompanionTabs, StoredCompanion, TabSnapshot};
use sweeploom_vault::LoginView;

use super::{fill_directly, rank, remember_rule, single_match, tab_match, target_from, visible};

fn tab_url(title: &str, tabs: &CompanionTabs) -> Option<String> {
    tab_match(title, tabs).map(|tab| tab.url.clone())
}

fn view(name: &str, user: &str, targets: &[&str]) -> LoginView {
    LoginView {
        name: name.to_owned(),
        username: user.to_owned(),
        targets: targets.iter().map(|text| (*text).to_owned()).collect(),
        sequence: None,
    }
}

fn target(exe: &str, title: &str, url: Option<&str>) -> Target {
    Target {
        exe: exe.to_owned(),
        title: title.to_owned(),
        url: url.map(str::to_owned),
    }
}

fn tab(id: i64, title: &str, url: &str) -> TabSnapshot {
    TabSnapshot {
        tab_id: id,
        window_id: 1,
        title: title.to_owned(),
        url: url.to_owned(),
        last_accessed_ms: None,
        pinned: false,
        audible: false,
        discarded: false,
        incognito: false,
    }
}

fn tabs(list: Vec<TabSnapshot>, active: Option<i64>) -> CompanionTabs {
    CompanionTabs {
        tabs: list,
        active_tab_id: active,
    }
}

#[test]
fn rank_puts_matches_first_and_breaks_ties_by_name() {
    let views = vec![
        view("zeta", "a", &["app:other.exe"]),
        view("work vpn", "me", &["app:FortiClient.exe"]),
        view("alpha", "b", &[]),
        view("beta vpn", "me", &["app:forticlient"]),
    ];
    let probe = target("FortiClient.exe", "FortiClient", None);
    let ranked = rank(views, Some(&probe));
    let names: Vec<&str> = ranked.iter().map(|r| r.login.name.as_str()).collect();
    assert_eq!(names, ["beta vpn", "work vpn", "alpha", "zeta"]);
    assert!(ranked[0].score > 0 && ranked[1].score > 0);
    assert_eq!(ranked[2].score, 0);
}

#[test]
fn rank_without_a_target_scores_nothing() {
    let ranked = rank(vec![view("b", "", &["app:x"]), view("a", "", &[])], None);
    assert!(ranked.iter().all(|item| item.score == 0));
    assert_eq!(ranked[0].login.name, "a");
}

#[test]
fn single_match_needs_exactly_one_hit() {
    let probe = target("chrome.exe", "Sign in", Some("https://github.com/login"));
    let one = rank(
        vec![view("gh", "u", &["site:github.com"]), view("x", "u", &[])],
        Some(&probe),
    );
    assert_eq!(single_match(&one).unwrap().login.name, "gh");
    let two = rank(
        vec![
            view("gh", "u", &["site:github.com"]),
            view("gh2", "u", &["github.com"]),
        ],
        Some(&probe),
    );
    assert!(single_match(&two).is_none());
    assert!(single_match(&rank(vec![view("x", "u", &[])], Some(&probe))).is_none());
}

#[test]
fn search_checks_name_username_and_rules() {
    let items = rank(
        vec![
            view("Work VPN", "sergii", &["app:FortiClient.exe"]),
            view("GitHub", "octo", &["site:github.com"]),
        ],
        None,
    );
    assert_eq!(visible(&items, "").len(), 2);
    assert_eq!(visible(&items, "forti").len(), 1);
    assert_eq!(visible(&items, "OCTO hub").len(), 1);
    assert!(visible(&items, "nothing").is_empty());
}

#[test]
fn tab_url_needs_a_title_match_and_never_guesses_the_active_tab() {
    let list = vec![
        tab(1, "Inbox", "https://mail.example.com/"),
        tab(2, "Sign in to GitHub", "https://github.com/login"),
        tab(3, "Docs", "https://docs.example.com/"),
    ];
    let state = tabs(list, Some(3));
    let window = "Sign in to GitHub - Google Chrome";
    assert_eq!(
        tab_url(window, &state).as_deref(),
        Some("https://github.com/login")
    );
    assert_eq!(tab_url("Something else - Google Chrome", &state), None);
    assert_eq!(tab_url("x", &tabs(Vec::new(), None)), None);
    assert_eq!(tab_url("x", &tabs(vec![tab(1, "a", "u")], None)), None);
}

#[test]
fn tab_url_prefers_the_active_tab_on_equal_titles() {
    let state = tabs(
        vec![
            tab(1, "Login", "https://one.example.com/"),
            tab(2, "Login", "https://two.example.com/"),
        ],
        Some(2),
    );
    assert_eq!(
        tab_url("Login - Brave", &state).as_deref(),
        Some("https://two.example.com/")
    );
}

#[test]
fn only_a_fresh_snapshot_of_a_browser_gives_a_url() {
    let window = |exe: &str| Window {
        handle: 1,
        pid: 2,
        exe: exe.to_owned(),
        title: "Login - Chrome".to_owned(),
    };
    let snapshot = StoredCompanion {
        written_unix_ms: 1_000,
        tabs: tabs(vec![tab(1, "Login", "https://a.example.com/")], Some(1)),
        instance_id: String::new(),
        epoch: 0,
    };
    let url = |exe: &str, now: u64| target_from(&window(exe), Some(&snapshot), now).target.url;
    assert_eq!(
        url("chrome.exe", 2_000).as_deref(),
        Some("https://a.example.com/")
    );
    assert_eq!(
        url("chrome.exe", 1_000 + sweeploom_browser::FRESH_MS + 1),
        None
    );
    assert_eq!(url("FortiClient.exe", 2_000), None);
    assert_eq!(
        target_from(&window("chrome.exe"), None, 2_000).target.url,
        None
    );
}

fn chrome(title: &str) -> Window {
    Window {
        handle: 1,
        pid: 2,
        exe: "chrome.exe".to_owned(),
        title: title.to_owned(),
    }
}

fn snapshot(list: Vec<TabSnapshot>, active: Option<i64>, at: u64) -> StoredCompanion {
    StoredCompanion {
        written_unix_ms: at,
        tabs: tabs(list, active),
        instance_id: String::new(),
        epoch: 0,
    }
}

#[test]
fn a_browser_is_filled_directly_only_for_the_fresh_active_tab() {
    let list = vec![
        tab(1, "Login", "https://a.example.com/"),
        tab(2, "Other", "u"),
    ];
    let fresh = snapshot(list.clone(), Some(1), 10_000);
    assert!(target_from(&chrome("Login - Chrome"), Some(&fresh), 20_000).direct);
    // Same tab, but the snapshot is older than the direct window.
    assert!(!target_from(&chrome("Login - Chrome"), Some(&fresh), 10_000 + 91_000).direct);
    // The title matches a tab that is not the active one.
    let other = snapshot(list.clone(), Some(2), 10_000);
    assert!(!target_from(&chrome("Login - Chrome"), Some(&other), 20_000).direct);
    // No title match: no URL and no direct fill (the active tab may be elsewhere).
    let miss = target_from(&chrome("Evil - Chrome"), Some(&fresh), 20_000);
    assert!(miss.target.url.is_none() && !miss.direct);
    assert!(!target_from(&chrome("Login - Chrome"), None, 20_000).direct);
    let forti = Window {
        exe: "FortiClient.exe".to_owned(),
        ..chrome("FortiClient")
    };
    assert!(target_from(&forti, None, 20_000).direct);
}

#[test]
fn browsers_fill_directly_only_on_a_host_rule() {
    let window = chrome("x");
    assert!(fill_directly(&window, 400) && fill_directly(&window, 350));
    assert!(!fill_directly(&window, 300) && !fill_directly(&window, 100));
    let app = Window {
        exe: "FortiClient.exe".to_owned(),
        ..chrome("x")
    };
    assert!(fill_directly(&app, 250));
}

#[test]
fn a_browser_is_never_remembered_as_a_whole() {
    let site = target("chrome.exe", "t", Some("https://github.com/login"));
    assert_eq!(remember_rule(&site).as_deref(), Some("site:github.com"));
    assert_eq!(remember_rule(&target("chrome.exe", "t", None)), None);
    assert_eq!(
        remember_rule(&target("FortiClient.exe", "t", None)).as_deref(),
        Some("app:FortiClient.exe")
    );
}
