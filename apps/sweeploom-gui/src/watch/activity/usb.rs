//! Removable-drive rules (A.6 of the spec): `app.usb_exec` at the first sighting of a program or
//! script on a removable volume, and the paths and keys it needs.

use std::collections::{HashMap, HashSet};
use std::path::{Path, PathBuf};
use std::time::{Duration, SystemTime};

use sweeploom_core::ProcessKey;
use sweeploom_watchos::drive::VolumeId;
use sweeploom_watchos::sign::Signature;

use super::super::allow::Identity;
use super::super::finding::Finding;
use super::super::memory::ms;
use super::super::places::{Places, canon_str};
use super::super::procs::{Proc, Procs};
use super::super::types::Severity;
use super::drives::Drives;
use super::files::root_of;

/// First sightings kept.
pub(super) const MAX_SEEN: usize = 2000;
/// A process is waited on this long for its drive and signature.
const PENDING: Duration = Duration::from_secs(120);
/// Script hosts and the option that comes before their script, if any.
const HOSTS: &[(&str, Option<&str>)] = &[
    ("wscript", None),
    ("cscript", None),
    ("mshta", None),
    ("powershell", Some("-file")),
    ("pwsh", Some("-file")),
    ("cmd", Some("/c")),
    ("python", None),
    ("python3", None),
    ("pythonw", None),
    ("node", None),
    ("java", Some("-jar")),
    ("bash", None),
    ("sh", None),
    ("zsh", None),
];

/// The script a script host runs, from its arguments.
pub(super) fn script_arg(norm: &str, argv: &[String]) -> Option<PathBuf> {
    let (_, flag) = HOSTS.iter().find(|(name, _)| *name == norm)?;
    let args = argv.get(1..)?;
    let at = match flag {
        Some(flag) => args.iter().position(|a| a.eq_ignore_ascii_case(flag))? + 1,
        None => args
            .iter()
            .position(|a| !a.starts_with('-') && !a.starts_with('/'))?,
    };
    let arg = args.get(at)?.trim_matches('"');
    (!arg.is_empty()).then(|| PathBuf::from(arg))
}

/// FNV-1a 64 of the parts.
pub(super) fn fnv(parts: &[&[u8]]) -> u64 {
    let mut hash: u64 = 0xcbf2_9ce4_8422_2325;
    for part in parts {
        for byte in part.iter().chain(&[0xff]) {
            hash ^= u64::from(*byte);
            hash = hash.wrapping_mul(0x0100_0000_01b3);
        }
    }
    hash
}

/// The first-sighting key: the volume, and the path below its root.
pub(super) fn sighting_key(volume: Option<&VolumeId>, root: &str, canon_path: &str) -> String {
    let id = volume.map_or_else(
        || root.to_owned(),
        |v| match v.serial {
            Some(serial) => format!("{serial:x}"),
            None => format!("{}|{}", v.label, v.size),
        },
    );
    let rel = canon_path.get(root.len()..).unwrap_or(canon_path);
    format!("{:016x}", fnv(&[id.as_bytes(), rel.as_bytes()]))
}

/// One process waiting for its drive facts.
#[derive(Clone, Debug)]
struct Wait {
    since: SystemTime,
    root: String,
    real_root: String,
    path: String,
    script: bool,
}

/// State of `app.usb_exec`.
#[derive(Debug, Default)]
pub(super) struct Usb {
    /// First-sighting key → unix ms. Persisted.
    pub seen: HashMap<String, u64>,
    done: HashSet<ProcessKey>,
    wait: HashMap<ProcessKey, Wait>,
}

/// What a sighting needs from the sample.
pub(super) struct Look<'a> {
    pub now: SystemTime,
    pub procs: &'a Procs,
    pub places: &'a Places,
    pub argv: &'a HashMap<ProcessKey, &'a [String]>,
}

impl Usb {
    /// Judge new processes; asks `drives` for what it does not know yet.
    pub(super) fn sample(&mut self, look: &Look<'_>, drives: &mut Drives) -> Vec<Finding> {
        let live: HashSet<ProcessKey> = look.procs.list.iter().map(|p| p.key).collect();
        self.done.retain(|key| live.contains(key));
        self.wait.retain(|key, _| live.contains(key));
        let mut out = Vec::new();
        for proc in &look.procs.list {
            if self.done.contains(&proc.key) {
                continue;
            }
            let wait = match self.wait.get(&proc.key) {
                Some(wait) => wait.clone(),
                None => match first_look(proc, look) {
                    Some(wait) => wait,
                    None => {
                        self.done.insert(proc.key);
                        continue;
                    }
                },
            };
            match self.decide(proc, &wait, look, drives) {
                Step::Wait => {
                    self.wait.insert(proc.key, wait);
                }
                Step::Done(finding) => {
                    self.wait.remove(&proc.key);
                    self.done.insert(proc.key);
                    out.extend(finding.map(|f| *f));
                }
            }
        }
        out
    }

    fn decide(&mut self, proc: &Proc, wait: &Wait, look: &Look<'_>, drives: &mut Drives) -> Step {
        let expired = look
            .now
            .duration_since(wait.since)
            .is_ok_and(|age| age > PENDING);
        let Some(known) = drives.get(&wait.root).cloned() else {
            drives.want_root(&wait.real_root, look.places.windows);
            return if expired {
                Step::Done(None)
            } else {
                Step::Wait
            };
        };
        if !known.kind.is_removable() {
            return Step::Done(None);
        }
        let key = sighting_key(known.volume.as_ref(), &wait.root, &wait.path);
        if self.seen.contains_key(&key) {
            return Step::Done(None);
        }
        // A script's exe is its host (wscript, python): catalog-signed system files read as
        // unsigned, so the host is never checked (A.8).
        let signature = match (&proc.exe_c, &proc.exe) {
            _ if wait.script => Some(Signature::Unknown),
            (Some(canon), Some(real)) => {
                drives.want_sig(canon, real);
                drives.signature(canon)
            }
            _ => Some(Signature::Unknown),
        };
        let Some(signature) = signature.or(expired.then_some(Signature::Unknown)) else {
            return Step::Wait;
        };
        self.seen.insert(key.clone(), ms(look.now));
        self.cap();
        let plugged = drives.arrived.get(&wait.root).copied();
        let sev = severity(proc, wait, signature, plugged);
        let label = known.label(&wait.root);
        Step::Done(Some(Box::new(finding(proc, look, wait, &label, key, sev))))
    }

    fn cap(&mut self) {
        if self.seen.len() <= MAX_SEEN {
            return;
        }
        let mut times: Vec<u64> = self.seen.values().copied().collect();
        times.sort_unstable();
        let cut = times[self.seen.len() - MAX_SEEN];
        self.seen.retain(|_, at| *at >= cut);
    }

    /// Forget first sightings (Clear alert history).
    pub(super) fn clear(&mut self) {
        self.seen.clear();
        self.done.clear();
        self.wait.clear();
    }
}

enum Step {
    Wait,
    Done(Option<Box<Finding>>),
}

/// The program or the script it runs, when either sits on a candidate root.
fn first_look(proc: &Proc, look: &Look<'_>) -> Option<Wait> {
    let windows = look.places.windows;
    let real_root = |path: &Path| {
        let text = path.to_string_lossy();
        let text = if windows {
            canon_str(&text, true)
        } else {
            text.into_owned()
        };
        root_of(&text, windows).filter(|root| super::files::candidate(root, look.places))
    };
    let argv = look.argv.get(&proc.key).copied().unwrap_or(&[]);
    let script = script_arg(&proc.norm, argv);
    let (path, is_script) = match (&proc.exe, script) {
        (Some(exe), _) if real_root(exe).is_some() => (exe.clone(), false),
        (_, Some(script)) if real_root(&script).is_some() => (script, true),
        _ => return None,
    };
    let root = real_root(&path)?;
    Some(Wait {
        since: look.now,
        root: canon_str(&root, windows),
        real_root: root,
        path: canon_str(&path.to_string_lossy(), windows),
        script: is_script,
    })
}

fn severity(proc: &Proc, wait: &Wait, sig: Signature, plugged: Option<SystemTime>) -> Severity {
    if matches!(proc.ident, Identity::Unverified) {
        return Severity::Medium;
    }
    let started = proc.started.unwrap_or(SystemTime::UNIX_EPOCH);
    let fresh_stick = plugged.is_some_and(|at| {
        started
            .duration_since(at)
            .is_ok_and(|gap| gap < Duration::from_secs(120))
    });
    if fresh_stick || wait.script || sig == Signature::Invalid {
        return Severity::High;
    }
    let portable = wait.path.contains("\\portableapps\\") || wait.path.contains(".app/");
    if sig == Signature::Valid && portable {
        return Severity::Low;
    }
    Severity::Medium
}

fn finding(
    proc: &Proc,
    look: &Look<'_>,
    wait: &Wait,
    drive: &str,
    key: String,
    sev: Severity,
) -> Finding {
    let what = if wait.script {
        "a script on"
    } else {
        "its program on"
    };
    let title = format!("{} started from a removable drive ({drive})", proc.name);
    let text = format!(
        "{} ran {what} {drive}: {}; first time this file was seen on this drive",
        proc.name,
        wait.path.get(wait.root.len()..).unwrap_or(&wait.path)
    );
    Finding::of("app.usb_exec", sev, proc, look.procs, key.clone(), title)
        .evidence(format!("{key}@{}", ms(look.now)), text)
}

impl super::drives::Known {
    /// "E: 'KINGSTON' (USB)" or "external drive /Volumes/Stick".
    pub(super) fn label(&self, root: &str) -> String {
        let name = self.volume.as_ref().map(|v| v.label.trim()).unwrap_or("");
        let what = match (self.bus, cfg!(target_os = "macos")) {
            (_, true) => "external drive".to_owned(),
            (Some(bus), false) => bus.to_uppercase(),
            (None, false) => "removable".to_owned(),
        };
        if name.is_empty() {
            format!("{} {what}", root.to_uppercase())
        } else {
            format!("{} '{name}', {what}", root.to_uppercase())
        }
    }
}

#[cfg(test)]
#[path = "tests_usb.rs"]
mod tests;
