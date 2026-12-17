//! Reading a git root's identity from disk (weavatrix-git; never contacts a remote).

use std::io::Read;
use std::path::Path;

use weavatrix_git::{HistoryOptions, Limits, Repository};

use crate::identity::{Identity, choose_remote, remote_urls};

/// Bytes of `config` read at most.
const MAX_CONFIG: u64 = 64 * 1024;
/// First-parent commits walked at most to find the root commit; a longer history gives `None`.
pub(crate) const ROOT_WALK: usize = 50_000;

/// Identity of the repository whose root is `path` (a `.git` directory or file directly in it).
///
/// Reads only the `[remote] url` entries of the config (64 KiB cap). The root commit is read
/// only when there is no remote and the clone is not shallow. A worktree whose main repository
/// cannot be opened (for example on an absent drive) gets a git identity with no remote.
#[must_use]
pub fn read_identity(path: &Path) -> Identity {
    let dot_git = path.join(".git");
    if std::fs::symlink_metadata(&dot_git).is_err() {
        return Identity::default();
    }
    let mut identity = Identity {
        git: true,
        ..Identity::default()
    };
    let limits = Limits {
        max_history_commits: ROOT_WALK,
        ..Limits::default()
    };
    let Ok(repo) = Repository::open_with_limits(path, limits) else {
        return identity;
    };
    let common = repo.common_dir();
    identity.remote = read_capped(&common.join("config"))
        .map(|text| remote_urls(&text))
        .and_then(|urls| choose_remote(&urls));
    identity.shallow = common.join("shallow").exists();
    if identity.remote.is_none() && !identity.shallow {
        identity.root_commit = root_commit(&repo);
    }
    identity
}

/// Hex id of the root commit reached by first parents from `HEAD`, or `None` when HEAD is
/// unborn, the walk fails, or the history is longer than the walk cap.
#[must_use]
pub fn root_commit(repo: &Repository) -> Option<String> {
    let head = repo.head().ok()?.target?;
    let options = HistoryOptions {
        max_commits: ROOT_WALK,
        first_parent: true,
        ..HistoryOptions::default()
    };
    let ids = repo.history_ids(head, options).ok()?;
    if ids.len() >= ROOT_WALK {
        return None;
    }
    let last = *ids.last()?;
    let meta = repo.commit_metadata(last).ok()?;
    meta.parents.is_empty().then(|| last.to_hex())
}

fn read_capped(path: &Path) -> Option<String> {
    let file = std::fs::File::open(path).ok()?;
    let mut bytes = Vec::new();
    file.take(MAX_CONFIG).read_to_end(&mut bytes).ok()?;
    Some(String::from_utf8_lossy(&bytes).into_owned())
}
