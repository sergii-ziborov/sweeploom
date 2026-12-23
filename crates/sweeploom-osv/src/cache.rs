//! What OSV said, kept in one file so a repeat check sends nothing.
//!
//! Which ids a package version has is kept for 24 hours. An advisory body is
//! kept for 7 days, or until a query reports a newer `modified` time. The file
//! holds package names, versions and advisory text only: no path, no project.

use std::collections::HashMap;
use std::io::Write;
use std::path::Path;
use std::time::{SystemTime, UNIX_EPOCH};

use serde::{Deserialize, Serialize};

use crate::advisory::Advisory;
use crate::model::PkgKey;

/// How long the ids of a package version are trusted.
pub const KEY_TTL: u64 = 24 * 3600;
/// How long an advisory body is trusted.
pub const ADVISORY_TTL: u64 = 7 * 24 * 3600;
/// The most package versions the file keeps. The oldest checks go first.
pub const MAX_KEYS: usize = 200_000;
/// The most advisory bodies the file keeps. The oldest fetches go first.
pub const MAX_ADVISORIES: usize = 50_000;
const VERSION: u32 = 2;

/// Seconds since the Unix epoch.
#[must_use]
pub fn now_secs() -> u64 {
    SystemTime::now()
        .duration_since(UNIX_EPOCH)
        .map_or(0, |elapsed| elapsed.as_secs())
}

/// The OSV answers kept between runs.
#[derive(Clone, Debug, Default)]
pub struct OsvCache {
    keys: HashMap<PkgKey, KeyEntry>,
    advisories: HashMap<String, AdvEntry>,
}

#[derive(Clone, Debug)]
struct KeyEntry {
    ids: Vec<String>,
    checked_at: u64,
}

#[derive(Clone, Debug)]
struct AdvEntry {
    fetched_at: u64,
    advisory: Advisory,
}

#[derive(Default, Serialize, Deserialize)]
struct File {
    #[serde(default)]
    version: u32,
    #[serde(default)]
    keys: Vec<KeyRow>,
    #[serde(default)]
    advisories: Vec<AdvRow>,
}

#[derive(Serialize, Deserialize)]
struct KeyRow {
    key: PkgKey,
    #[serde(default)]
    ids: Vec<String>,
    #[serde(default)]
    at: u64,
}

#[derive(Serialize, Deserialize)]
struct AdvRow {
    #[serde(default)]
    at: u64,
    advisory: Advisory,
}

impl OsvCache {
    /// An empty cache.
    #[must_use]
    pub fn new() -> Self {
        Self::default()
    }

    /// Read the cache file. A missing, unreadable or wrong-version file gives
    /// an empty cache: it is only a cache.
    #[must_use]
    pub fn load(path: &Path) -> Self {
        let Ok(text) = std::fs::read_to_string(path) else {
            return Self::new();
        };
        let Ok(file) = serde_json::from_str::<File>(&text) else {
            return Self::new();
        };
        if file.version != VERSION {
            return Self::new();
        }
        Self {
            keys: file
                .keys
                .into_iter()
                .map(|row| {
                    let entry = KeyEntry {
                        ids: row.ids,
                        checked_at: row.at,
                    };
                    (row.key, entry)
                })
                .collect(),
            advisories: file
                .advisories
                .into_iter()
                .map(|row| {
                    let entry = AdvEntry {
                        fetched_at: row.at,
                        advisory: row.advisory,
                    };
                    (entry.advisory.id.clone(), entry)
                })
                .collect(),
        }
    }

    /// Write the cache atomically: a temporary file, then a rename. Keeps the
    /// newest [`MAX_KEYS`] package versions and [`MAX_ADVISORIES`] advisories.
    ///
    /// # Errors
    /// The folder or file cannot be written.
    pub fn save(&self, path: &Path) -> std::io::Result<()> {
        let mut keys: Vec<_> = self.keys.iter().collect();
        keys.sort_by(|a, b| b.1.checked_at.cmp(&a.1.checked_at).then(a.0.cmp(b.0)));
        keys.truncate(MAX_KEYS);
        let mut advisories: Vec<_> = self.advisories.values().collect();
        advisories
            .sort_by(|a, b| (b.fetched_at, &a.advisory.id).cmp(&(a.fetched_at, &b.advisory.id)));
        advisories.truncate(MAX_ADVISORIES);
        let file = File {
            version: VERSION,
            keys: keys
                .into_iter()
                .map(|(key, entry)| KeyRow {
                    key: key.clone(),
                    ids: entry.ids.clone(),
                    at: entry.checked_at,
                })
                .collect(),
            advisories: advisories
                .into_iter()
                .map(|entry| AdvRow {
                    at: entry.fetched_at,
                    advisory: entry.advisory.clone(),
                })
                .collect(),
        };
        let text = serde_json::to_string(&file).map_err(std::io::Error::other)?;
        if let Some(parent) = path.parent().filter(|dir| !dir.as_os_str().is_empty()) {
            std::fs::create_dir_all(parent)?;
        }
        let tmp = path.with_extension("json.tmp");
        let mut out = std::fs::File::create(&tmp)?;
        out.write_all(text.as_bytes())?;
        out.sync_all()?;
        drop(out);
        std::fs::rename(&tmp, path)
    }

    /// How many package versions are remembered.
    #[must_use]
    pub fn key_count(&self) -> usize {
        self.keys.len()
    }

    /// How many advisory bodies are remembered.
    #[must_use]
    pub fn advisory_count(&self) -> usize {
        self.advisories.len()
    }

    /// The ids for `key`, when they were checked less than [`KEY_TTL`] ago.
    pub(crate) fn fresh_ids(&self, key: &PkgKey, now: u64) -> Option<(&[String], u64)> {
        let entry = self.keys.get(key)?;
        (now.saturating_sub(entry.checked_at) < KEY_TTL).then_some((&entry.ids, entry.checked_at))
    }

    /// The ids for `key` however old, for when OSV cannot be reached.
    pub(crate) fn any_ids(&self, key: &PkgKey) -> Option<(&[String], u64)> {
        let entry = self.keys.get(key)?;
        Some((&entry.ids, entry.checked_at))
    }

    pub(crate) fn put_ids(&mut self, key: PkgKey, ids: Vec<String>, now: u64) {
        self.keys.insert(
            key,
            KeyEntry {
                ids,
                checked_at: now,
            },
        );
    }

    /// The advisory when it is younger than [`ADVISORY_TTL`] and no query has
    /// reported a later `modified` time than the one it holds.
    pub(crate) fn fresh_advisory(
        &self,
        id: &str,
        now: u64,
        seen_modified: Option<&str>,
    ) -> Option<&Advisory> {
        let entry = self.advisories.get(id)?;
        let aged = now.saturating_sub(entry.fetched_at) >= ADVISORY_TTL;
        let changed = seen_modified.is_some_and(|seen| {
            !entry.advisory.modified.is_empty() && seen > entry.advisory.modified.as_str()
        });
        (!aged && !changed).then_some(&entry.advisory)
    }

    /// The advisory however old, for when OSV cannot be reached.
    pub(crate) fn any_advisory(&self, id: &str) -> Option<&Advisory> {
        self.advisories.get(id).map(|entry| &entry.advisory)
    }

    pub(crate) fn put_advisory(&mut self, advisory: Advisory, now: u64) {
        self.advisories.insert(
            advisory.id.clone(),
            AdvEntry {
                fetched_at: now,
                advisory,
            },
        );
    }
}

#[cfg(test)]
#[path = "cache_tests.rs"]
mod tests;
