//! Matching a captured window (and its browser URL) against login rules.

/// What a login is about to be typed into.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Target {
    /// Executable file name, for example `FortiClient.exe`.
    pub exe: String,
    /// Window title.
    pub title: String,
    /// Page URL when the window is a browser and the tab is known.
    pub url: Option<String>,
}

impl Target {
    /// Lowercase host of the URL: no scheme, userinfo, port or path, and no
    /// leading `www.`.
    pub fn host(&self) -> Option<String> {
        self.url.as_deref().and_then(parse_host)
    }
}

const BROWSERS: [&str; 9] = [
    "chrome", "msedge", "firefox", "brave", "opera", "vivaldi", "arc", "chromium", "browser",
];

/// Whether an executable name belongs to a web browser (case-insensitive,
/// with or without `.exe`).
pub fn is_browser(exe: &str) -> bool {
    let lower = exe.trim().to_lowercase();
    BROWSERS.contains(&stem(&lower))
}

/// Score how well `rules` describe `target`. Zero means no match.
pub fn match_score(rules: &[String], target: &Target) -> u32 {
    let host = target.host();
    let exe = target.exe.trim().to_lowercase();
    let title = target.title.to_lowercase();
    rules
        .iter()
        .map(|rule| rule_score(rule.trim(), host.as_deref(), &exe, &title))
        .max()
        .unwrap_or(0)
}

/// The rule to remember for `target`: `site:<host>`, else `app:<exe>`, else
/// `title:<title>`.
pub fn suggest_rule(target: &Target) -> String {
    if let Some(host) = target.host() {
        format!("site:{host}")
    } else if !target.exe.trim().is_empty() {
        format!("app:{}", target.exe.trim())
    } else {
        format!("title:{}", target.title.trim())
    }
}

fn rule_score(rule: &str, host: Option<&str>, exe: &str, title: &str) -> u32 {
    let lower = rule.to_lowercase();
    if let Some(name) = lower.strip_prefix("app:") {
        return if exe_matches(name.trim(), exe) {
            300
        } else {
            0
        };
    }
    if let Some(site) = lower.strip_prefix("site:") {
        return if host_matches(site, host) { 400 } else { 0 };
    }
    if let Some(text) = lower.strip_prefix("title:") {
        let text = text.trim();
        return if !text.is_empty() && title.contains(text) {
            200
        } else {
            0
        };
    }
    if lower.contains('.') && host_matches(&lower, host) {
        350
    } else if exe_matches(&lower, exe) {
        250
    } else if lower.contains('.') && (host.is_some() || is_browser(exe)) {
        // A page sets its own title: never let it stand in for a host rule.
        0
    } else if lower.chars().count() >= 3 && title.contains(&lower) {
        100
    } else {
        0
    }
}

fn exe_matches(name: &str, exe: &str) -> bool {
    !name.is_empty() && !exe.is_empty() && (name == exe || name == stem(exe))
}

fn host_matches(rule: &str, host: Option<&str>) -> bool {
    let (Some(host), Some(rule)) = (host, parse_host(rule)) else {
        return false;
    };
    host == rule
        || host
            .strip_suffix(rule.as_str())
            .is_some_and(|rest| rest.ends_with('.'))
}

fn stem(lower: &str) -> &str {
    lower.strip_suffix(".exe").unwrap_or(lower)
}

fn parse_host(text: &str) -> Option<String> {
    let text = text.trim();
    let rest = text.split_once("://").map_or(text, |(_, rest)| rest);
    let end = rest.find(['/', '?', '#', '\\']).unwrap_or(rest.len());
    let authority = &rest[..end];
    let authority = authority.rsplit_once('@').map_or(authority, |(_, h)| h);
    let host = if authority.starts_with('[') {
        authority.find(']').map_or(authority, |i| &authority[..=i])
    } else {
        authority.split(':').next().unwrap_or("")
    };
    let host = host.trim_end_matches('.').to_lowercase();
    let host = host.strip_prefix("www.").unwrap_or(&host);
    (!host.is_empty()).then(|| host.to_string())
}

#[cfg(test)]
#[path = "matching_tests.rs"]
mod tests;
