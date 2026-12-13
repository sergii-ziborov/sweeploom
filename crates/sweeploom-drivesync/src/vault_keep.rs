//! Vault copies in `.sweeploom-sync\vault`: names, listing and retention (B.4.9 #4, B.4.8 #12).
//!
//! Names: `vault.slv.<yyyymmdd-hhmmss>.json` (verified), `….unverified.json` (structure only,
//! the vault was locked), `….damaged.json` (failed a later check; never deleted).

use std::collections::HashSet;
use std::io;
use std::path::{Path, PathBuf};
use std::time::SystemTime;

use crate::clock::{Stamp, from_ns, iso_week};
use crate::fs::TargetFs;

const KEEP_RECENT: usize = 5;
const KEEP_WEEKS: i64 = 8;
const KEEP_UNVERIFIED: usize = 3;

/// The check state in a copy's name.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(crate) enum State {
    Verified,
    Unverified,
    Damaged,
}

/// One copy on the drive.
#[derive(Clone, Debug, PartialEq, Eq)]
pub(crate) struct Backup {
    pub name: String,
    pub secs: i64,
    pub state: State,
}

/// The name of a copy taken at `secs`.
pub(crate) fn name_for(secs: i64, state: State) -> String {
    let ts = Stamp::from_secs(secs).compact();
    match state {
        State::Verified => format!("vault.slv.{ts}.json"),
        State::Unverified => format!("vault.slv.{ts}.unverified.json"),
        State::Damaged => format!("vault.slv.{ts}.damaged.json"),
    }
}

/// Parse a copy's name.
pub(crate) fn parse(name: &str) -> Option<Backup> {
    let rest = name.strip_prefix("vault.slv.")?.strip_suffix(".json")?;
    let (ts, state) = match rest.split_once('.') {
        None => (rest, State::Verified),
        Some((ts, "unverified")) => (ts, State::Unverified),
        Some((ts, "damaged")) => (ts, State::Damaged),
        Some(_) => return None,
    };
    let secs = Stamp::parse_compact(ts)?.secs();
    Some(Backup {
        name: name.to_owned(),
        secs,
        state,
    })
}

/// Every copy in `dir`, newest first. A missing folder is empty.
pub(crate) fn list(fs: &dyn TargetFs, dir: &Path) -> io::Result<Vec<Backup>> {
    let mut out: Vec<Backup> = match fs.read_dir(dir) {
        Ok(list) => list
            .into_iter()
            .filter(|e| !e.meta.is_dir)
            .filter_map(|e| parse(&e.name))
            .collect(),
        Err(e) if e.kind() == io::ErrorKind::NotFound => Vec::new(),
        Err(e) => return Err(e),
    };
    out.sort_by(|a, b| b.secs.cmp(&a.secs).then_with(|| b.name.cmp(&a.name)));
    Ok(out)
}

/// Copies to delete after a new copy (input newest first, with each copy's header `id`): keep
/// the 5 newest verified, the newest verified of each of the last 8 ISO weeks, the 3 newest
/// unverified, and the newest copy of every header id. Damaged copies are never deleted.
pub(crate) fn to_delete(backups: &[(Backup, Option<String>)], now_secs: i64) -> Vec<&str> {
    let mut keep: HashSet<&str> = HashSet::new();
    let verified = || backups.iter().filter(|(b, _)| b.state == State::Verified);
    keep.extend(verified().take(KEEP_RECENT).map(|(b, _)| b.name.as_str()));
    // The 5 most recent copies stay whatever their state: while copies are not yet
    // confirmed, unverified ones must not wipe the recent history.
    keep.extend(
        backups
            .iter()
            .filter(|(b, _)| b.state != State::Damaged)
            .take(KEEP_RECENT)
            .map(|(b, _)| b.name.as_str()),
    );
    let this_week = iso_week(now_secs);
    for w in 0..KEEP_WEEKS {
        let week = this_week - 7 * w;
        if let Some((b, _)) = verified().find(|(b, _)| iso_week(b.secs) == week) {
            keep.insert(&b.name);
        }
    }
    let unverified = backups.iter().filter(|(b, _)| b.state == State::Unverified);
    keep.extend(
        unverified
            .take(KEEP_UNVERIFIED)
            .map(|(b, _)| b.name.as_str()),
    );
    let mut ids: HashSet<&Option<String>> = HashSet::new();
    for (b, id) in backups.iter().filter(|(b, _)| b.state != State::Damaged) {
        if ids.insert(id) {
            keep.insert(&b.name);
        }
    }
    backups
        .iter()
        .filter(|(b, _)| b.state != State::Damaged && !keep.contains(b.name.as_str()))
        .map(|(b, _)| b.name.as_str())
        .collect()
}

/// A vault copy on a drive, for the UI.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct VaultBackup {
    /// Full path through the drive's meta folder.
    pub path: PathBuf,
    /// When it was taken (UTC stamp in the name).
    pub when: SystemTime,
    /// Opened with the key, not only structure-checked.
    pub verified: bool,
    /// Failed a check after it was copied.
    pub damaged: bool,
}

/// The vault copies on a drive, newest first (`meta` is its `.sweeploom-sync`).
pub fn vault_backups(meta: &Path, fs: &dyn TargetFs) -> io::Result<Vec<VaultBackup>> {
    let dir = meta.join("vault");
    Ok(list(fs, &dir)?
        .into_iter()
        .map(|b| VaultBackup {
            path: dir.join(&b.name),
            when: from_ns(b.secs.saturating_mul(1_000_000_000)),
            verified: b.state == State::Verified,
            damaged: b.state == State::Damaged,
        })
        .collect())
}

/// The header `id` of a vault file, if it has one.
pub(crate) fn header_id(bytes: &[u8]) -> Option<String> {
    let v: serde_json::Value = serde_json::from_slice(bytes).ok()?;
    v.get("id")?.as_str().map(str::to_owned)
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::clock::days_from_civil;

    const DAY: i64 = 86_400;

    fn b(secs: i64, state: State, id: &str) -> (Backup, Option<String>) {
        (
            Backup {
                name: name_for(secs, state),
                secs,
                state,
            },
            Some(id.to_owned()),
        )
    }

    #[test]
    fn names_round_trip() {
        let secs = days_from_civil(2026, 12, 10) * DAY + 3723;
        for state in [State::Verified, State::Unverified, State::Damaged] {
            let name = name_for(secs, state);
            assert_eq!(
                parse(&name),
                Some(Backup {
                    name: name.clone(),
                    secs,
                    state
                })
            );
        }
        assert_eq!(
            name_for(secs, State::Unverified),
            "vault.slv.20261210-010203.unverified.json"
        );
        assert!(
            parse("vault.slv.json").is_none()
                && parse("vault.slv.20261210-010203.x.json").is_none()
        );
        assert_eq!(
            header_id(br#"{"version":2,"id":"9f2c"}"#).as_deref(),
            Some("9f2c")
        );
        assert_eq!(header_id(b"{}"), None);
    }

    #[test]
    fn retention_keeps_recent_weekly_unverified_and_one_per_id() {
        let now = days_from_civil(2026, 12, 10) * DAY;
        let mut all = Vec::new();
        for d in 0..20 {
            all.push(b(now - d * DAY, State::Verified, "A"));
        }
        for w in 3..12 {
            all.push(b(now - w * 7 * DAY - 3600, State::Verified, "A"));
        }
        for d in 0..5 {
            all.push(b(now - d * DAY - 60, State::Unverified, "A"));
        }
        all.push(b(now - 400 * DAY, State::Verified, "B"));
        all.push(b(now - 500 * DAY, State::Damaged, "A"));
        all.sort_by_key(|x| std::cmp::Reverse(x.0.secs));
        let gone: HashSet<&str> = to_delete(&all, now).into_iter().collect();
        let kept: Vec<&(Backup, Option<String>)> = all
            .iter()
            .filter(|(b, _)| !gone.contains(b.name.as_str()))
            .collect();
        let count = |s: State| kept.iter().filter(|(b, _)| b.state == s).count();
        assert_eq!(count(State::Unverified), 3);
        assert_eq!(count(State::Damaged), 1, "damaged copies are never deleted");
        assert!(
            kept.iter().any(|(_, id)| id.as_deref() == Some("B")),
            "the only copy of id B stays"
        );
        let weeks: HashSet<i64> = kept
            .iter()
            .filter(|(b, _)| b.state == State::Verified)
            .map(|(b, _)| iso_week(b.secs))
            .collect();
        assert!(
            weeks.len() >= 8,
            "one per week of the last 8 weeks: {weeks:?}"
        );
        assert_eq!(
            count(State::Verified),
            5 + 6 + 1,
            "5 recent, the weeks they do not cover, and id B"
        );
    }
}
