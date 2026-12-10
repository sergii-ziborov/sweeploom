//! Verdict for generated output: live process, tracked files, Git state, recent writes.
//!
//! A dirty or unreadable worktree does not block build output that Git ignores
//! and provably tracks nothing in: cleaning it cannot touch a source file. That
//! case is a warning, and only while the folder is quiet. If the index could not
//! be read, nothing proves the folder untracked, so it stays a blocker.

use std::cell::RefCell;
use std::path::{Path, PathBuf};
use std::time::SystemTime;

use sweeploom_core::eligibility::RECENT_WRITE;
use sweeploom_core::{Blocker, ProcessSnapshot, Warning};
use weavatrix_git::WorktreeSafetyLevel;

use crate::git::{GitSafety, inspect};
use crate::git_output::{OutputGit, RepoView};
use crate::size::{Newest, newest_mtime};

/// What stands between one generated folder and a clean.
#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub(crate) struct Guard {
    /// Hard blocker, if any.
    pub blocker: Option<Blocker>,
    /// Caution that does not stop the clean.
    pub warning: Option<Warning>,
    /// Specific words for the blocker, such as `cargo.exe is using it`.
    pub detail: Option<String>,
    /// Newest write found while proving the folder quiet.
    pub newest: Option<SystemTime>,
}

impl Guard {
    fn block(blocker: Blocker) -> Self {
        Self {
            blocker: Some(blocker),
            ..Self::default()
        }
    }
}

/// Process and Git verdicts shared by every output folder of one project.
pub(crate) struct ProjectGuard {
    busy: Option<String>,
    git: GitSafety,
    view: Option<RepoView>,
}

impl ProjectGuard {
    /// Git is read only when no matching process already blocks the project.
    pub(crate) fn new(
        project: &Path,
        processes: &[ProcessSnapshot],
        tools: &[&str],
        git: &dyn Fn(&Path) -> GitSafety,
    ) -> Self {
        let busy = busy_process(project, processes, tools);
        if busy.is_some() {
            return Self {
                busy,
                git: GitSafety::NotARepository,
                view: None,
            };
        }
        let git = git(project);
        let view = if matches!(git, GitSafety::NotARepository) {
            None
        } else {
            RepoView::open(project)
        };
        Self { busy, git, view }
    }

    /// Verdicts for the output folders of this project, in the order of `paths`.
    ///
    /// Outer folders are judged first: a quiet `target` already proves
    /// `target/debug` quiet, so a big tree is walked once, not once per offer.
    pub(crate) fn outputs(&self, paths: &[&Path]) -> Vec<Guard> {
        let mut order: Vec<usize> = (0..paths.len()).collect();
        order.sort_by_key(|&index| paths[index].as_os_str().len());
        let memo = RefCell::new(Vec::new());
        let mut verdicts = vec![Guard::default(); paths.len()];
        for index in order {
            verdicts[index] = self.output(paths[index], &memo);
        }
        verdicts
    }

    fn output(&self, path: &Path, memo: &RefCell<Vec<(PathBuf, Newest)>>) -> Guard {
        if let Some(name) = &self.busy {
            return Guard {
                detail: Some(format!("{name} is using it")),
                ..Guard::block(Blocker::ActiveProcess)
            };
        }
        let probe = self.view.as_ref().and_then(|view| view.probe(path));
        decide(&self.git, probe, &|| quiet_of(path, memo))
    }
}

/// Newest write under `path`, reusing a quiet, fully read outer folder.
fn quiet_of(path: &Path, memo: &RefCell<Vec<(PathBuf, Newest)>>) -> Newest {
    let since = quiet_since();
    let outer = memo.borrow().iter().find_map(|(root, found)| {
        let quiet = found.complete && !found.at.zip(since).is_some_and(|(at, s)| at >= s);
        (quiet && path.starts_with(root)).then_some(*found)
    });
    if let Some(found) = outer {
        return found;
    }
    let found = newest_mtime(path, since);
    memo.borrow_mut().push((path.to_path_buf(), found));
    found
}

/// Apply-time Git check for one generated folder, read fresh.
///
/// `newest_write` is the newest modification time the caller already measured
/// under `path`. `None` means cleaning may go on.
#[must_use]
pub fn generated_git_blocker(path: &Path, newest_write: Option<SystemTime>) -> Option<Blocker> {
    let git = inspect(path);
    let probe = if matches!(git, GitSafety::NotARepository) {
        None
    } else {
        RepoView::open(path).and_then(|view| view.probe(path))
    };
    decide(&git, probe, &|| Newest {
        at: newest_write,
        complete: true,
    })
    .blocker
}

/// Process names that mean a Rust build is running.
pub(crate) const CARGO_TOOLS: [&str; 2] = ["cargo", "rustc"];
/// Process names that mean a Node/Bun tool is running.
pub(crate) const NODE_TOOLS: [&str; 5] = ["node", "npm", "pnpm", "yarn", "bun"];
/// Process names that mean a Python tool is running.
pub(crate) const PYTHON_TOOLS: [&str; 6] = ["python", "python3", "pip", "poetry", "uv", "pytest"];

/// Name of a build or dev tool whose working directory is inside `project`.
///
/// Apply-time form of the plan-time project check: a build started from the
/// project root after planning has not written to its output folder yet, so
/// looking only at paths under that folder would miss it. The ecosystem of the
/// planned folder is not known here, so every tool list counts (fail closed).
#[must_use]
pub fn busy_dev_process(project: &Path, processes: &[ProcessSnapshot]) -> Option<String> {
    let tools: Vec<&str> = [&CARGO_TOOLS[..], &NODE_TOOLS[..], &PYTHON_TOOLS[..]].concat();
    busy_process(project, processes, &tools)
}

fn busy_process(project: &Path, processes: &[ProcessSnapshot], tools: &[&str]) -> Option<String> {
    processes
        .iter()
        .find(|process| {
            process
                .cwd
                .as_ref()
                .is_some_and(|cwd| cwd.starts_with(project))
                && {
                    let name = process.name.to_ascii_lowercase();
                    tools.iter().any(|tool| name.contains(tool))
                }
        })
        .map(|process| process.name.clone())
}

fn quiet_since() -> Option<SystemTime> {
    SystemTime::now().checked_sub(RECENT_WRITE)
}

/// Tracked files inside always block. Then the worktree state decides.
pub(crate) fn decide(
    git: &GitSafety,
    probe: Option<OutputGit>,
    newest: &dyn Fn() -> Newest,
) -> Guard {
    if probe.is_some_and(|found| found.tracked == Some(true)) {
        return Guard::block(Blocker::TrackedInOutput);
    }
    match git {
        GitSafety::NotARepository => Guard::default(),
        GitSafety::Unknown => ignored_output(
            probe,
            Blocker::UnknownGitState,
            Warning::GitStateUnknown,
            newest,
        ),
        GitSafety::Known(safety, changes) => match safety.level {
            WorktreeSafetyLevel::Clean | WorktreeSafetyLevel::IgnoredOnly => Guard::default(),
            WorktreeSafetyLevel::HasUntracked => ignored_output(
                probe,
                Blocker::UntrackedFiles,
                Warning::UncommittedChanges(*changes),
                newest,
            ),
            WorktreeSafetyLevel::DirtyTracked => ignored_output(
                probe,
                Blocker::DirtyTrackedFiles,
                Warning::UncommittedChanges(*changes),
                newest,
            ),
            WorktreeSafetyLevel::Unknown => Guard::block(Blocker::UnknownGitState),
        },
    }
}

/// A worktree Git cannot call clean is acceptable only for a quiet folder that Git
/// ignores and whose index is known to hold no file inside it.
fn ignored_output(
    probe: Option<OutputGit>,
    blocker: Blocker,
    warning: Warning,
    newest: &dyn Fn() -> Newest,
) -> Guard {
    if !probe.is_some_and(|found| found.ignored && found.tracked == Some(false)) {
        return Guard::block(blocker);
    }
    let found = newest();
    let recent = found
        .at
        .zip(quiet_since())
        .is_some_and(|(at, since)| at >= since);
    if recent {
        return Guard {
            newest: found.at,
            ..Guard::block(Blocker::RecentWrite)
        };
    }
    if !found.complete {
        return Guard {
            newest: found.at,
            ..Guard::block(Blocker::UnknownEvidence)
        };
    }
    Guard {
        warning: Some(warning),
        newest: found.at,
        ..Guard::default()
    }
}

#[cfg(test)]
#[path = "git_guard_tests.rs"]
mod tests;
