//! bun.lock, the text lockfile: JSON with comments and trailing commas.
//!
//! Each `packages` value is an array whose first item is `name@version` and
//! whose second is the registry URL, empty for the default registry. Only
//! entries on the default or the public npm registry are sent. Workspace,
//! git, file, and alias entries have a `:` after the `@` and are not packages
//! on a registry. A private default registry set in bunfig.toml cannot be seen
//! from the lockfile.

use serde_json::Value;

use crate::model::{Package, push};

use super::other::host_of;

const FILE: &str = "bun.lock";
const PUBLIC_HOSTS: [&str; 2] = ["registry.npmjs.org", "registry.yarnpkg.com"];

pub(super) fn collect(text: &str, out: &mut Vec<Package>, notes: &mut Vec<String>) -> bool {
    let Ok(doc) = serde_json::from_str::<Value>(&plain_json(text)) else {
        return false;
    };
    let Some(items) = doc.get("packages").and_then(Value::as_object) else {
        return false;
    };
    let mut skipped = 0;
    for item in items.values() {
        let Some(array) = item.as_array() else {
            continue;
        };
        let Some(spec) = array.first().and_then(Value::as_str) else {
            continue;
        };
        let Some(at) = spec.get(1..).and_then(|rest| rest.rfind('@')) else {
            continue;
        };
        let (name, version) = (&spec[..=at], &spec[at + 2..]);
        if semver::Version::parse(version).is_err() {
            continue;
        }
        let registry = array.get(1).and_then(Value::as_str);
        if !name.contains(':') && registry.is_some_and(is_public) {
            push(out, name, version, "npm", FILE);
        } else {
            skipped += 1;
        }
    }
    if skipped > 0 {
        notes.push(format!(
            "{FILE} entries from another registry were not sent: {skipped}."
        ));
    }
    true
}

/// The default registry (empty) or a public npm host.
fn is_public(registry: &str) -> bool {
    registry.is_empty()
        || (registry.starts_with("https://")
            && host_of(registry).is_some_and(|host| PUBLIC_HOSTS.contains(&host.as_str())))
}

/// `text` without `//` and `/* */` comments and without the commas before a
/// closing `}` or `]`, so a JSON parser accepts it.
pub(super) fn plain_json(text: &str) -> String {
    let mut out = String::with_capacity(text.len());
    let mut chars = text.chars().peekable();
    let mut in_string = false;
    while let Some(ch) = chars.next() {
        if in_string {
            out.push(ch);
            match ch {
                '\\' => out.extend(chars.next()),
                '"' => in_string = false,
                _ => {}
            }
            continue;
        }
        match (ch, chars.peek()) {
            ('"', _) => {
                in_string = true;
                out.push(ch);
            }
            ('/', Some('/')) => {
                for next in chars.by_ref() {
                    if next == '\n' {
                        out.push('\n');
                        break;
                    }
                }
            }
            ('/', Some('*')) => {
                chars.next();
                let mut last = ' ';
                for next in chars.by_ref() {
                    if last == '*' && next == '/' {
                        break;
                    }
                    last = next;
                }
            }
            _ => out.push(ch),
        }
    }
    drop_trailing_commas(&out)
}

fn drop_trailing_commas(text: &str) -> String {
    let chars: Vec<char> = text.chars().collect();
    let mut out = String::with_capacity(text.len());
    let mut in_string = false;
    let mut at = 0;
    while at < chars.len() {
        let ch = chars[at];
        if in_string {
            out.push(ch);
            if ch == '\\' {
                at += 1;
                out.extend(chars.get(at));
            } else if ch == '"' {
                in_string = false;
            }
        } else if ch == ',' {
            let next = chars[at + 1..].iter().find(|c| !c.is_whitespace());
            if !matches!(next, Some('}' | ']')) {
                out.push(ch);
            }
        } else {
            in_string = ch == '"';
            out.push(ch);
        }
        at += 1;
    }
    out
}
