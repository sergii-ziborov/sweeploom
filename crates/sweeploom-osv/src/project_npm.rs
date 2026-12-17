//! Resolved npm dependencies from both formats of package-lock.json (and the
//! same format under the name npm-shrinkwrap.json).
//!
//! Only entries whose `resolved` URL is on the public npm registry are sent.
//! An entry with no `resolved`, or one that resolves elsewhere, may be a
//! private package, so its name stays on this machine and is counted in a note.

use serde_json::Value;

use crate::model::{Package, push};

const PUBLIC_REGISTRY: &str = "https://registry.npmjs.org/";

pub(super) fn collect(
    file: &str,
    text: &str,
    out: &mut Vec<Package>,
    notes: &mut Vec<String>,
) -> bool {
    let Ok(doc) = serde_json::from_str::<Value>(text) else {
        return false;
    };
    let mut skipped = 0;
    let complete = if let Some(items) = doc.get("packages").and_then(Value::as_object) {
        for (path, item) in items {
            if let Some((_, inferred)) = path.rsplit_once("node_modules/") {
                let name = item.get("name").and_then(Value::as_str).unwrap_or(inferred);
                package(file, name, item, out, &mut skipped);
            }
        }
        true
    } else if let Some(items) = doc.get("dependencies").and_then(Value::as_object) {
        legacy(file, items, out, &mut skipped);
        true
    } else {
        false
    };
    if skipped > 0 {
        notes.push(format!(
            "{file} entries without a registry.npmjs.org source were not sent: {skipped}."
        ));
    }
    complete
}

fn legacy(
    file: &str,
    root: &serde_json::Map<String, Value>,
    out: &mut Vec<Package>,
    skipped: &mut usize,
) {
    let mut pending = vec![root];
    while let Some(items) = pending.pop() {
        for (name, item) in items {
            package(file, name, item, out, skipped);
            if let Some(children) = item.get("dependencies").and_then(Value::as_object) {
                pending.push(children);
            }
        }
    }
}

fn package(file: &str, name: &str, item: &Value, out: &mut Vec<Package>, skipped: &mut usize) {
    if item.get("link").and_then(Value::as_bool) == Some(true) {
        return;
    }
    let Some(version) = item.get("version").and_then(Value::as_str) else {
        return;
    };
    if semver::Version::parse(version).is_err() {
        return;
    }
    let public = item
        .get("resolved")
        .and_then(Value::as_str)
        .is_some_and(|url| url.starts_with(PUBLIC_REGISTRY));
    if public {
        push(out, name, version, "npm", file);
    } else {
        *skipped += 1;
    }
}
