//! File rules over open-file batches (W.3): sensitive holders, install
//! scripts and mass document rewrites. Pure: the batch was read elsewhere.

use std::collections::{HashMap, HashSet, VecDeque};
use std::path::PathBuf;
use std::time::{Duration, SystemTime};

use sweeploom_core::ProcessKey;
use sweeploom_procio::OpenFile;

use super::allow::group;
use super::finding::{BLIND_CONTENTS, FRESH, Finding, ODD, escalate};
use super::memory::Memory;
use super::places::{Places, parent};
use super::procs::{Proc, Procs};
use super::readers::{self, Class};
use super::types::Severity;

/// Paths kept per process.
pub(crate) const KEEP_PER_PROC: usize = 512;
/// Document paths kept per actor while their folders are looked up.
const PENDING_MAX: usize = 128;
/// The mass-write window.
const DOC_WINDOW: Duration = Duration::from_secs(600);
/// Build folders whose writes never count as documents.
const BUILD_DIRS: &[&str] = &[
    "target",
    "node_modules",
    ".venv",
    "obj",
    "bin",
    "build",
    "dist",
];
/// Verified toolchains that write many files on purpose.
const TOOLCHAINS: &[&str] = &[
    "git", "cargo", "rustc", "link", "cl", "msbuild", "dotnet", "node", "esbuild",
];

/// One kept open path.
#[derive(Clone, Debug, PartialEq, Eq)]
pub(crate) struct Held {
    /// Canonical path.
    pub canon: String,
    /// Path as listed.
    pub path: PathBuf,
    /// Open for writing.
    pub write: bool,
    /// Sensitive class, if any.
    pub class: Option<Class>,
}

/// Keep only sensitive paths and document writes; drop the rest at once.
pub(crate) fn keep(items: Vec<OpenFile>, places: &Places) -> Vec<Held> {
    let mut kept = Vec::new();
    for item in items {
        let canon = places.canon(&item.path);
        let class = readers::class(&canon, places);
        let doc = item.write && places.in_docs(&canon);
        if class.is_some() || doc {
            kept.push(Held {
                canon,
                path: item.path,
                write: item.write,
                class,
            });
            if kept.len() >= KEEP_PER_PROC {
                break;
            }
        }
    }
    kept
}

/// Document writes per actor, across mini-batches.
#[derive(Default)]
pub(crate) struct DocWrites {
    seen: HashMap<String, VecDeque<(String, u32, SystemTime)>>,
    /// Paths per actor whose folder is not looked up yet: `(path, batch, when)`.
    pending: HashMap<String, Vec<(String, u32, SystemTime)>>,
    /// Folders whose project status the next meta pass should look up.
    pub ask_roots: HashMap<String, PathBuf>,
}

/// What a file judgement may read.
pub(crate) struct FileCtx<'a> {
    /// Batch arrival.
    pub now: SystemTime,
    /// The latest sample's processes.
    pub procs: &'a Procs,
    /// Known folders.
    pub places: &'a Places,
    /// What Watch remembers.
    pub mem: &'a Memory,
    /// Processes with a public flow in the last 5 minutes.
    pub public: &'a HashSet<ProcessKey>,
    /// Number of this hot mini-batch, when it is one.
    pub hot_batch: Option<u32>,
}

fn has_public(ctx: &FileCtx, proc: &Proc) -> bool {
    ctx.public.contains(&proc.key)
        || ctx
            .procs
            .children(proc.key)
            .any(|child| ctx.public.contains(&child.key))
}

fn title(proc: &Proc, class: Class) -> String {
    let what = match class {
        Class::BrowserStore {
            browser,
            cookies: true,
            ..
        } => format!("{browser}'s cookie database"),
        Class::BrowserStore { browser, .. } => format!("{browser}'s saved-login database"),
        Class::SshKey => "an SSH private key".to_owned(),
        Class::CloudCreds(_) => "a cloud credentials file".to_owned(),
        Class::PasswordDb { own: true } => "the SweepLoom vault".to_owned(),
        Class::PasswordDb { own: false } => "a password database".to_owned(),
        Class::Wallet { .. } => "a crypto wallet".to_owned(),
    };
    format!("{} had {what} open", proc.name)
}

/// Judge one sensitive path held by `proc`.
fn sensitive(ctx: &FileCtx, proc: &Proc, held: &Held, class: Class) -> Option<Finding> {
    let package = (readers::interpreter(proc) || proc.norm == "build-script-build")
        && readers::package_code(proc);
    let (rule, severity, title) = if package {
        let severity = if has_public(ctx, proc) {
            Severity::High
        } else {
            Severity::Medium
        };
        let title = format!(
            "{} ran a package script that had {} open",
            proc.name,
            class.target()
        );
        ("file.install_script", severity, title)
    } else if readers::expected(class, proc) {
        return None;
    } else {
        let severity = match class {
            Class::SshKey | Class::CloudCreds(_) => {
                escalate(Severity::Medium, proc, ctx.mem, ctx.now, ODD | FRESH)
            }
            _ => Severity::High,
        };
        (class.rule(), severity, title(proc, class))
    };
    let text = format!("Open: {}", held.path.display());
    let mut finding = Finding::of(rule, severity, proc, ctx.procs, class.target(), title)
        .evidence(held.canon.clone(), text)
        .blind(BLIND_CONTENTS);
    finding.path = Some(held.path.clone());
    Some(finding)
}

/// A document path that counts toward mass writes: in a docs folder, not a
/// build folder, and looked up as outside any project. `None` while the
/// folder's project status is not known yet (it is queued for the next lookup).
fn counts(ctx: &FileCtx, held: &Held, docs: &mut DocWrites) -> Option<bool> {
    let sep = ctx.places.sep();
    if !held.write || !ctx.places.in_docs(&held.canon) {
        return Some(false);
    }
    if held.canon.split(sep).any(|part| BUILD_DIRS.contains(&part)) {
        return Some(false);
    }
    let dir = parent(&held.canon, sep);
    match ctx.mem.roots.peek(dir) {
        Some(inside) => Some(!inside),
        None => {
            if let Some(real) = held.path.parent() {
                docs.ask_roots.insert(dir.to_owned(), real.to_path_buf());
            }
            None
        }
    }
}
fn mass_skip(proc: &Proc) -> bool {
    let skip =
        group::SYNC_BACKUP | group::ARCHIVER | group::OFFICE | group::IDE_SHELL | group::PHOTO;
    let verified = matches!(proc.ident, super::allow::Identity::Verified(_));
    proc.dev
        || proc.system
        || proc.is(skip)
        || (verified && TOOLCHAINS.contains(&proc.norm.as_str()))
}

/// Mass writes by one hot actor: >= 5 documents over >= 3 mini-batches in 10 minutes.
fn mass_write(ctx: &FileCtx, proc: &Proc, held: &[Held], docs: &mut DocWrites) -> Option<Finding> {
    let batch = ctx.hot_batch?;
    if mass_skip(proc) || !ctx.mem.hot(proc.key) {
        return None;
    }
    let fresh = |at: &SystemTime| {
        ctx.now
            .duration_since(*at)
            .is_ok_and(|age| age <= DOC_WINDOW)
    };
    // Paths whose folder was unknown count once its lookup has arrived: an
    // encryptor that moves from folder to folder is always one folder ahead.
    let mut waiting = docs.pending.remove(&proc.actor_key).unwrap_or_default();
    let sep = ctx.places.sep();
    let mut counted: Vec<(String, u32, SystemTime)> = Vec::new();
    waiting.retain(
        |(path, at_batch, at)| match ctx.mem.roots.peek(parent(path, sep)) {
            Some(inside) => {
                if !inside && fresh(at) {
                    counted.push((path.clone(), *at_batch, *at));
                }
                false
            }
            None => fresh(at),
        },
    );
    for item in held {
        match counts(ctx, item, docs) {
            Some(true) => counted.push((item.canon.clone(), batch, ctx.now)),
            None if waiting.len() < PENDING_MAX
                && !waiting.iter().any(|(path, _, _)| *path == item.canon) =>
            {
                waiting.push((item.canon.clone(), batch, ctx.now));
            }
            _ => {}
        }
    }
    if !waiting.is_empty() {
        docs.pending.insert(proc.actor_key.clone(), waiting);
    }
    let log = docs.seen.entry(proc.actor_key.clone()).or_default();
    log.extend(counted);
    log.retain(|(_, _, at)| fresh(at));
    while log.len() > 256 {
        log.pop_front();
    }
    let distinct: HashSet<&str> = log.iter().map(|(path, _, _)| path.as_str()).collect();
    let batches: HashSet<u32> = log.iter().map(|(_, batch, _)| *batch).collect();
    if distinct.len() < 5 || batches.len() < 3 {
        return None;
    }
    let severity = escalate(Severity::Medium, proc, ctx.mem, ctx.now, ODD | FRESH);
    let n = distinct.len();
    let title = format!("{} rewrote {n} documents in 10 minutes", proc.name);
    let text = format!(
        "{n} documents open for writing across {} checks",
        batches.len()
    );
    let key = format!("{}@{}", proc.instance(), n / 5);
    Some(
        Finding::of(
            "file.mass_write",
            severity,
            proc,
            ctx.procs,
            String::new(),
            title,
        )
        .evidence(key, text)
        .blind(BLIND_CONTENTS),
    )
}

/// Judge one batch. One finding per (process, rule, class); install scripts
/// replace the class finding for the same holder.
pub(crate) fn judge(
    ctx: &FileCtx,
    batch: &[(ProcessKey, Vec<Held>)],
    docs: &mut DocWrites,
) -> Vec<Finding> {
    let mut out = Vec::new();
    for (key, held) in batch {
        let Some(proc) = ctx.procs.get(*key) else {
            continue;
        };
        let mut seen: HashSet<(&'static str, &'static str)> = HashSet::new();
        for item in held {
            let Some(class) = item.class else {
                continue;
            };
            if let Some(finding) = sensitive(ctx, proc, item, class)
                && seen.insert((finding.rule, class.target()))
            {
                out.push(finding);
            }
        }
        out.extend(mass_write(ctx, proc, held, docs));
    }
    out
}
