//! Git's view of one generated output folder: ignored or not, tracked or not.
//!
//! Nothing here is cached. Apply-time revalidation relies on a fresh read.

use std::path::{Path, PathBuf};
use std::sync::Arc;

use weavatrix_git::{Index, Repository};

use crate::ignore_rules::IgnoreRules;

/// What Git says about a generated folder.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(crate) struct OutputGit {
    /// Git ignores the folder (`.gitignore`, a nested one, or `info/exclude`).
    pub ignored: bool,
    /// `Some(true)` when the index lists a file inside it, `None` when the
    /// index could not be read.
    pub tracked: Option<bool>,
}

/// One repository's ignore files and index, read once for several folders.
pub(crate) struct RepoView {
    root: PathBuf,
    index: Option<Arc<Index>>,
}

impl RepoView {
    /// The repository holding `path`, found by walking up to a `.git`.
    pub(crate) fn open(path: &Path) -> Option<Self> {
        let root = crate::git::repository_root(path)?;
        let index = Repository::open(&root)
            .ok()
            .and_then(|repository| repository.index_shared().ok());
        Some(Self { root, index })
    }

    /// Classify `path`. `None` when it is not inside this repository.
    pub(crate) fn probe(&self, path: &Path) -> Option<OutputGit> {
        let relative = relative(&self.root, path)?;
        Some(OutputGit {
            ignored: self.ignored(path, &relative),
            tracked: self.index.as_ref().map(|index| tracks(index, &relative)),
        })
    }

    fn ignored(&self, path: &Path, relative: &str) -> bool {
        let mut rules = IgnoreRules::default();
        push_file(&mut rules, "", &self.root.join(".git/info/exclude"));
        push_file(&mut rules, "", &self.root.join(".gitignore"));
        let parent = relative.rsplit_once('/').map_or("", |(dir, _)| dir);
        let mut prefix = String::new();
        for part in parent.split('/').filter(|part| !part.is_empty()) {
            if !prefix.is_empty() {
                prefix.push('/');
            }
            prefix.push_str(part);
            push_file(
                &mut rules,
                &prefix,
                &self.root.join(&prefix).join(".gitignore"),
            );
        }
        rules.ignores(relative, true) || ignores_itself(path)
    }
}

/// Some tools write `.gitignore` containing `*` inside the folder they generate.
///
/// Any `!` rule re-includes files, so such a folder may hold work Git does not
/// ignore: it counts only when it has a `*` line and no negation.
fn ignores_itself(path: &Path) -> bool {
    let Ok(text) = std::fs::read_to_string(path.join(".gitignore")) else {
        return false;
    };
    let lines = || text.lines().map(str::trim);
    lines().any(|line| line == "*") && !lines().any(|line| line.starts_with('!'))
}

fn push_file(rules: &mut IgnoreRules, prefix: &str, file: &Path) {
    if let Ok(text) = std::fs::read_to_string(file) {
        rules.push(prefix, &text);
    }
}

fn relative(root: &Path, path: &Path) -> Option<String> {
    let rest = path.strip_prefix(root).ok()?;
    let text = rest.to_string_lossy().replace('\\', "/");
    (!text.is_empty()).then_some(text)
}

/// True when the index holds a path under `directory/`. The index is sorted.
fn tracks(index: &Index, directory: &str) -> bool {
    let prefix = format!("{directory}/").into_bytes();
    let entries = index.entries();
    let at = entries.partition_point(|entry| entry.path.as_slice() < prefix.as_slice());
    entries
        .get(at)
        .is_some_and(|entry| entry.path.starts_with(&prefix))
}
