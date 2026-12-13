//! Resolved npm dependencies from both formats of package-lock.json.

use serde_json::Value;

use crate::model::{Package, push};

pub(super) fn collect(text: &str, out: &mut Vec<Package>) -> bool {
    let Ok(doc) = serde_json::from_str::<Value>(text) else {
        return false;
    };
    if let Some(items) = doc.get("packages").and_then(Value::as_object) {
        for (path, item) in items {
            if let Some((_, inferred)) = path.rsplit_once("node_modules/") {
                let name = item.get("name").and_then(Value::as_str).unwrap_or(inferred);
                package(name, item, out);
            }
        }
        return true;
    }
    let Some(items) = doc.get("dependencies").and_then(Value::as_object) else {
        return false;
    };
    legacy(items, out);
    true
}

fn legacy(root: &serde_json::Map<String, Value>, out: &mut Vec<Package>) {
    let mut pending = vec![root];
    while let Some(items) = pending.pop() {
        for (name, item) in items {
            package(name, item, out);
            if let Some(children) = item.get("dependencies").and_then(Value::as_object) {
                pending.push(children);
            }
        }
    }
}

fn package(name: &str, item: &Value, out: &mut Vec<Package>) {
    if item.get("link").and_then(Value::as_bool) == Some(true)
        || item
            .get("resolved")
            .and_then(Value::as_str)
            .is_some_and(|url| !url.starts_with("https://registry.npmjs.org/"))
    {
        return;
    }
    let Some(version) = item.get("version").and_then(Value::as_str) else {
        return;
    };
    if semver::Version::parse(version).is_ok() {
        push(out, name, version, "npm", "package-lock.json");
    }
}
