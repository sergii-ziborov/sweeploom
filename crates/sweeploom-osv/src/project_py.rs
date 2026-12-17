//! Python lockfiles: poetry.lock, uv.lock, pdm.lock (all TOML) and Pipfile.lock
//! (JSON). A package is sent only when its entry says it came from PyPI, or
//! (pdm.lock, which has no index field) names no other source.

use serde_json::Value;

use crate::model::{Package, push};

use super::other::{PYPI_HOSTS, host_of};

/// The PEP 503 name: lowercase, with each run of `-`, `_` and `.` as one `-`.
pub(super) fn pypi_name(name: &str) -> String {
    let mut out = String::with_capacity(name.len());
    for ch in name.trim().chars() {
        if matches!(ch, '-' | '_' | '.') {
            if !out.ends_with('-') {
                out.push('-');
            }
        } else {
            out.push(ch.to_ascii_lowercase());
        }
    }
    out
}

fn is_pypi(url: &str) -> bool {
    url.starts_with("https://")
        && host_of(url).is_some_and(|host| PYPI_HOSTS.contains(&host.as_str()))
}

fn packages(text: &str) -> Option<Vec<toml::Value>> {
    let doc = text.parse::<toml::Table>().ok()?;
    doc.get("package")?.as_array().cloned()
}

fn field<'a>(item: &'a toml::Value, key: &str) -> Option<&'a str> {
    item.get(key)?.as_str()
}

fn skipped_note(file: &str, skipped: usize, notes: &mut Vec<String>) {
    if skipped > 0 {
        notes.push(format!(
            "{file} packages from another index, a git repository, or a path were not sent: {skipped}."
        ));
    }
}

/// poetry.lock: a package with no `[package.source]` is from PyPI; one with a
/// `legacy` source is from PyPI only when that source's URL is.
pub(super) fn poetry(text: &str, out: &mut Vec<Package>, notes: &mut Vec<String>) -> bool {
    let Some(items) = packages(text) else {
        return false;
    };
    let mut skipped = 0;
    for item in &items {
        let (Some(name), Some(version)) = (field(item, "name"), field(item, "version")) else {
            continue;
        };
        let public = item.get("source").is_none_or(|source| {
            field(source, "type") == Some("legacy") && field(source, "url").is_some_and(is_pypi)
        });
        if public {
            push(out, &pypi_name(name), version, "PyPI", "poetry.lock");
        } else {
            skipped += 1;
        }
    }
    skipped_note("poetry.lock", skipped, notes);
    true
}

/// uv.lock: `source = { registry = "https://pypi.org/simple" }` is PyPI. The
/// project itself (`virtual`, `editable`) has no registry and is not a note.
pub(super) fn uv(text: &str, out: &mut Vec<Package>, notes: &mut Vec<String>) -> bool {
    let Some(items) = packages(text) else {
        return false;
    };
    let mut skipped = 0;
    for item in &items {
        let (Some(name), Some(version), Some(source)) = (
            field(item, "name"),
            field(item, "version"),
            item.get("source"),
        ) else {
            continue;
        };
        if source.get("virtual").is_some() || source.get("editable").is_some() {
            continue;
        }
        if field(source, "registry").is_some_and(is_pypi) {
            push(out, &pypi_name(name), version, "PyPI", "uv.lock");
        } else {
            skipped += 1;
        }
    }
    skipped_note("uv.lock", skipped, notes);
    true
}

/// pdm.lock records no index, so a package is sent unless it names a git
/// repository or a URL. Entries for a local path or an editable install are
/// the project's own code and are dropped without a note.
pub(super) fn pdm(text: &str, out: &mut Vec<Package>, notes: &mut Vec<String>) -> bool {
    let Some(items) = packages(text) else {
        return false;
    };
    let mut skipped = 0;
    for item in &items {
        let (Some(name), Some(version)) = (field(item, "name"), field(item, "version")) else {
            continue;
        };
        if item.get("path").is_some() || item.get("editable").is_some() {
            continue;
        }
        if ["git", "url", "revision", "ref"]
            .iter()
            .any(|key| item.get(key).is_some())
        {
            skipped += 1;
        } else {
            push(out, &pypi_name(name), version, "PyPI", "pdm.lock");
        }
    }
    skipped_note("pdm.lock", skipped, notes);
    true
}

/// Pipfile.lock: when every `_meta.sources` entry is PyPI every package is
/// public; otherwise only a package whose `index` names a PyPI source is.
pub(super) fn pipfile(text: &str, out: &mut Vec<Package>, notes: &mut Vec<String>) -> bool {
    let Ok(doc) = serde_json::from_str::<Value>(text) else {
        return false;
    };
    let sources: &[Value] = doc
        .pointer("/_meta/sources")
        .and_then(Value::as_array)
        .map_or(&[], Vec::as_slice);
    let url_of = |source: &Value| {
        source
            .get("url")
            .and_then(Value::as_str)
            .is_some_and(is_pypi)
    };
    let all_public = !sources.is_empty() && sources.iter().all(url_of);
    let mut skipped = 0;
    let mut seen_section = false;
    for section in ["default", "develop"] {
        let Some(items) = doc.get(section).and_then(Value::as_object) else {
            continue;
        };
        seen_section = true;
        for (name, item) in items {
            let Some(version) = item
                .get("version")
                .and_then(Value::as_str)
                .and_then(|version| version.strip_prefix("=="))
            else {
                skipped += usize::from(
                    ["git", "ref", "hg", "svn"]
                        .iter()
                        .any(|key| item.get(key).is_some()),
                );
                continue;
            };
            let index = item.get("index").and_then(Value::as_str);
            let public = all_public
                || index.is_some_and(|index| {
                    sources.iter().any(|source| {
                        source.get("name").and_then(Value::as_str) == Some(index) && url_of(source)
                    })
                });
            if public {
                push(out, &pypi_name(name), version, "PyPI", "Pipfile.lock");
            } else {
                skipped += 1;
            }
        }
    }
    skipped_note("Pipfile.lock", skipped, notes);
    seen_section
}
