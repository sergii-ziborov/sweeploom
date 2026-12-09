use super::*;

fn target(exe: &str, title: &str, url: Option<&str>) -> Target {
    Target {
        exe: exe.into(),
        title: title.into(),
        url: url.map(str::to_string),
    }
}

fn rules(list: &[&str]) -> Vec<String> {
    list.iter().map(|r| (*r).to_string()).collect()
}

#[test]
fn host_strips_scheme_userinfo_port_path_and_www() {
    let t = target(
        "chrome.exe",
        "",
        Some("https://me:pw@WWW.GitHub.com:8443/a/b?q=1#x"),
    );
    assert_eq!(t.host().as_deref(), Some("github.com"));
    let t = target("", "", Some("http://example.org"));
    assert_eq!(t.host().as_deref(), Some("example.org"));
    let t = target("", "", Some("github.com/login"));
    assert_eq!(t.host().as_deref(), Some("github.com"));
    let t = target("", "", Some("http://[::1]:8080/x"));
    assert_eq!(t.host().as_deref(), Some("[::1]"));
    assert_eq!(target("", "", None).host(), None);
    assert_eq!(target("", "", Some("https:///x")).host(), None);
}

#[test]
fn site_rule_matches_host_and_subdomains_only() {
    let t = target("chrome.exe", "Gist", Some("https://gist.github.com/x"));
    assert_eq!(match_score(&rules(&["site:github.com"]), &t), 400);
    assert_eq!(match_score(&rules(&["SITE:GitHub.com"]), &t), 400);
    let evil = target("chrome.exe", "", Some("https://evilgithub.com/"));
    assert_eq!(match_score(&rules(&["site:github.com"]), &evil), 0);
    let www = target("chrome.exe", "", Some("https://www.github.com/"));
    assert_eq!(match_score(&rules(&["site:github.com"]), &www), 400);
    let no_url = target("chrome.exe", "github.com", None);
    assert_eq!(match_score(&rules(&["site:github.com"]), &no_url), 0);
}

#[test]
fn app_rule_matches_exe_or_stem_exactly() {
    let t = target("FortiClient.exe", "FortiClient", None);
    assert_eq!(match_score(&rules(&["app:FortiClient.exe"]), &t), 300);
    assert_eq!(match_score(&rules(&["app:forticlient"]), &t), 300);
    assert_eq!(match_score(&rules(&["app:forti"]), &t), 0);
    assert_eq!(match_score(&rules(&["app:"]), &t), 0);
}

#[test]
fn title_rule_is_a_substring() {
    let t = target("x.exe", "Corp VPN - Sign In", None);
    assert_eq!(match_score(&rules(&["title:corp vpn"]), &t), 200);
    assert_eq!(match_score(&rules(&["title:other"]), &t), 0);
    assert_eq!(match_score(&rules(&["title:"]), &t), 0);
}

#[test]
fn bare_rules_pick_host_then_exe_then_title() {
    let t = target(
        "firefox.exe",
        "GitHub sign in",
        Some("https://github.com/login"),
    );
    assert_eq!(match_score(&rules(&["github.com"]), &t), 350);
    assert_eq!(match_score(&rules(&["firefox"]), &t), 250);
    assert_eq!(match_score(&rules(&["sign in"]), &t), 100);
    assert_eq!(match_score(&rules(&["si"]), &t), 0);
    assert_eq!(match_score(&rules(&["nothing"]), &t), 0);
}

#[test]
fn score_is_the_maximum_over_rules() {
    let t = target("chrome.exe", "Mail", Some("https://mail.example.com/"));
    let r = rules(&["app:chrome", "site:example.com", "title:mail"]);
    assert_eq!(match_score(&r, &t), 400);
    assert_eq!(match_score(&[], &t), 0);
}

#[test]
fn suggest_prefers_site_then_app_then_title() {
    let t = target("chrome.exe", "T", Some("https://www.Example.com/x"));
    assert_eq!(suggest_rule(&t), "site:example.com");
    assert_eq!(
        suggest_rule(&target("FortiClient.exe", "T", None)),
        "app:FortiClient.exe"
    );
    assert_eq!(
        suggest_rule(&target("", "Some Title", None)),
        "title:Some Title"
    );
}

#[test]
fn browsers_are_recognised() {
    for exe in [
        "chrome.exe",
        "MSEdge.EXE",
        "firefox",
        "brave.exe",
        "Opera",
        "vivaldi",
        "arc",
        "chromium",
        "browser.exe",
    ] {
        assert!(is_browser(exe), "{exe}");
    }
    assert!(!is_browser("FortiClient.exe"));
    assert!(!is_browser(""));
}

#[test]
fn a_host_rule_is_never_matched_through_the_page_title() {
    let spoof = target(
        "chrome.exe",
        "github.com - Sign in",
        Some("https://evil.io/"),
    );
    assert_eq!(match_score(&rules(&["github.com"]), &spoof), 0);
    let unknown = target("msedge.exe", "github.com - Sign in", None);
    assert_eq!(match_score(&rules(&["github.com"]), &unknown), 0);
    let app = target("Tool.exe", "github.com dashboard", None);
    assert_eq!(match_score(&rules(&["github.com"]), &app), 100);
}
