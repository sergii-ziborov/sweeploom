//! composer.lock and requirements.txt, with the privacy filters that keep
//! private package names off the wire.
//!
//! Neither file says where a name was published as reliably as Cargo.lock does,
//! so a name is sent only when the file points at a public host.

use serde_json::Value;

use crate::model::{Package, push};

/// Hosts a Packagist `dist` or `source` URL may use for a package to be sent.
const COMPOSER_HOSTS: [&str; 5] = [
    "packagist.org",
    "repo.packagist.org",
    "github.com",
    "api.github.com",
    "codeload.github.com",
];
/// Package indexes whose names are public.
const PYPI_HOSTS: [&str; 2] = ["pypi.org", "pypi.python.org"];

/// Host of an `https://`, `ssh://` or `git@host:path` URL, lowercase, with no
/// user info or port. `None` for a path or anything with no host.
pub(super) fn host_of(url: &str) -> Option<String> {
    let url = url.trim();
    let authority = match url.split_once("://") {
        Some((_, rest)) => rest.split(['/', '?', '#']).next()?,
        None => url.split_once(':')?.0,
    };
    let host = authority.rsplit('@').next()?;
    let host = match host.strip_prefix('[') {
        Some(inner) => inner.split(']').next()?,
        None => host.split(':').next()?,
    };
    let host = host.trim_end_matches('.').to_ascii_lowercase();
    (!host.is_empty()).then_some(host)
}

pub(super) fn composer(text: &str, out: &mut Vec<Package>, notes: &mut Vec<String>) -> bool {
    let Ok(doc) = serde_json::from_str::<Value>(text) else {
        return false;
    };
    let mut private = 0;
    for key in ["packages", "packages-dev"] {
        let Some(items) = doc.get(key).and_then(Value::as_array) else {
            continue;
        };
        for item in items {
            let (Some(name), Some(version)) = (
                item.get("name").and_then(Value::as_str),
                item.get("version").and_then(Value::as_str),
            ) else {
                continue;
            };
            if public_source(item) {
                push(
                    out,
                    name,
                    version.trim().trim_start_matches('v'),
                    "Packagist",
                    "composer.lock",
                );
            } else {
                private += 1;
            }
        }
    }
    if private > 0 {
        notes.push(format!(
            "composer.lock packages whose dist or source is not on packagist.org or github.com were not sent: {private}."
        ));
    }
    true
}

/// Every `dist.url` and `source.url` is on a public host, and there is one.
fn public_source(item: &Value) -> bool {
    let urls: Vec<&str> = ["dist", "source"]
        .iter()
        .filter_map(|key| item.get(key)?.get("url")?.as_str())
        .collect();
    !urls.is_empty()
        && urls
            .iter()
            .all(|url| host_of(url).is_some_and(|host| COMPOSER_HOSTS.contains(&host.as_str())))
}

pub(super) fn requirements(text: &str, out: &mut Vec<Package>, notes: &mut Vec<String>) -> bool {
    if let Some(index) = private_index(text) {
        notes.push(format!(
            "requirements.txt uses a package index other than pypi.org ({index}), so none of its packages were sent."
        ));
        return true;
    }
    let mut complete = true;
    for line in text.lines() {
        let line = line.split('#').next().unwrap_or_default().trim();
        if line.is_empty() || line.starts_with("--hash=") {
            continue;
        }
        let Some((name, version)) = line.split_once("==") else {
            complete = false;
            continue;
        };
        let name = name.split('[').next().unwrap_or(name).trim();
        let version = version
            .split([';', ' ', '\t', '\\'])
            .next()
            .unwrap_or_default();
        if name.is_empty()
            || !name
                .chars()
                .all(|ch| ch.is_ascii_alphanumeric() || "-_.".contains(ch))
            || !version.starts_with(|ch: char| ch.is_ascii_digit())
            || version.contains(['*', '=', ',', '<', '>', '!', '@'])
        {
            complete = false;
            continue;
        }
        push(
            out,
            &name.to_ascii_lowercase().replace('_', "-"),
            version,
            "PyPI",
            "requirements.txt",
        );
    }
    complete
}

/// The first `--index-url`, `-i` or `--extra-index-url` that is not on a public
/// index (or `--no-index`), as the host to show. `None` when the file is clean.
fn private_index(text: &str) -> Option<String> {
    for line in text.lines() {
        let line = line.split('#').next().unwrap_or_default().trim();
        if line == "--no-index" {
            return Some("--no-index".to_owned());
        }
        let long = line
            .strip_prefix("--index-url")
            .or_else(|| line.strip_prefix("--extra-index-url"));
        let Some(value) = long.or_else(|| line.strip_prefix("-i")) else {
            continue;
        };
        // `--index-urlx` is some other option; `-ihttps://...` is `-i` with its value.
        if long.is_some() && !value.is_empty() && !value.starts_with(['=', ' ', '\t']) {
            continue;
        }
        let value = value.trim_start_matches(['=', ' ', '\t']).trim();
        match host_of(value) {
            Some(host) if PYPI_HOSTS.contains(&host.as_str()) => {}
            Some(host) => return Some(host),
            None => return Some("unknown host".to_owned()),
        }
    }
    None
}
