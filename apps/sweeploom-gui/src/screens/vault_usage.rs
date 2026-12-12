//! When each item was last used, for the "Recently used" sort. Names and timestamps only, in
//! `app_data/vault-usage.json`; never a title, a value or a secret.

use std::collections::HashMap;
use std::path::PathBuf;

use sweeploom_vault::Layout;

fn path() -> PathBuf {
    Layout::current().root.join("vault-usage.json")
}

/// The saved times, or nothing when the file is missing or unreadable.
#[must_use]
pub(crate) fn load() -> HashMap<String, i64> {
    std::fs::read_to_string(path())
        .ok()
        .and_then(|text| serde_json::from_str(&text).ok())
        .unwrap_or_default()
}

/// Write the map through a temporary file and a rename. A failure only loses the sort order.
pub(crate) fn save(usage: &HashMap<String, i64>) {
    let target = path();
    let Ok(bytes) = serde_json::to_vec(usage) else {
        return;
    };
    let temp = target.with_extension("json.tmp");
    if let Some(parent) = target.parent() {
        let _ = std::fs::create_dir_all(parent);
    }
    if std::fs::write(&temp, bytes).is_ok() && std::fs::rename(&temp, &target).is_err() {
        let _ = std::fs::remove_file(&temp);
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn times_round_trip_through_the_app_data_override() {
        let dir = std::env::temp_dir().join(format!("sweeploom-usage-{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&dir);
        let _guard = crate::screens::vault::support::app_data(&dir);
        assert!(load().is_empty());
        let mut usage = HashMap::new();
        usage.insert("github-work".to_owned(), 1_765_300_000_000);
        save(&usage);
        assert_eq!(load(), usage);
        let _ = std::fs::remove_dir_all(&dir);
    }
}
