//! One sample's processes, with identity and places worked out once.
//!
//! SweepLoom's own process and everything it started are dropped here, by
//! pid and parent chain, before any rule runs.

use std::collections::{HashMap, HashSet};
use std::path::PathBuf;
use std::time::{Duration, SystemTime};

use sweeploom_core::{ProcessKey, ProcessSafetyClass, ProcessSnapshot};

use super::allow::{self, Identity, group};
use super::memory::Memory;
use super::places::{self, Places};
use super::types::{Actor, ProcessCard};

/// One process as the rules see it.
#[derive(Clone, Debug)]
pub(crate) struct Proc {
    /// Identity across samples.
    pub key: ProcessKey,
    /// Image name as sampled.
    pub name: String,
    /// Lower case, no `.exe`.
    pub norm: String,
    /// Executable, when readable.
    pub exe: Option<PathBuf>,
    /// Canonical exe.
    pub exe_c: Option<String>,
    /// Command line as sampled (the sampler already hid secrets).
    pub command: String,
    /// `command`, lower case.
    pub cmd_l: String,
    /// Canonical working directory.
    pub cwd_c: Option<String>,
    /// Parent, when alive and matched.
    pub parent: Option<ProcessKey>,
    /// Start time.
    pub started: Option<SystemTime>,
    /// Time running.
    pub runtime: Duration,
    /// Name-based class from the sampler.
    pub class: ProcessSafetyClass,
    /// CPU percent of one core.
    pub cpu: f32,
    /// Bytes written since the previous sample.
    pub write_delta: u64,
    /// What the process proved about itself.
    pub ident: Identity,
    /// An OS binary, by path.
    pub system: bool,
    /// The dev set: a developer class AND a verified DEV_TOOL entry.
    pub dev: bool,
    /// Build output or dependencies, or inside a project.
    pub dev_path: bool,
    /// `odd_place` and not `dev_path`.
    pub odd: bool,
    /// The `fresh` escalator.
    pub fresh: bool,
    /// Dedupe key: canonical exe with versions normalised, else the name.
    pub actor_key: String,
}

impl Proc {
    /// Who, for an alert.
    pub(crate) fn actor(&self) -> Actor {
        Actor {
            name: self.name.clone(),
            exe: self.exe.clone(),
        }
    }

    /// Verified in any of `groups`.
    pub(crate) fn is(&self, groups: u32) -> bool {
        self.ident.is(groups)
    }

    /// `pid@start`, an evidence key for "this process instance".
    pub(crate) fn instance(&self) -> String {
        format!("{}@{}", self.key.pid, self.key.started_at_unix_ms)
    }

    /// Exe readable.
    pub(crate) fn readable(&self) -> bool {
        self.exe_c.is_some()
    }

    /// The quiet network rules judge this process. An elevated program (no
    /// readable exe, so never allowlisted and never escalated) is judged like any
    /// other; only Windows' own service names are left out, because their traffic
    /// and listeners are routine and cannot be told from a fake without the path.
    pub(crate) fn judged(&self) -> bool {
        const OS_ONLY: &[&str] = &["system", "registry", "idle"];
        let os_name = || {
            OS_ONLY.contains(&self.norm.as_str())
                || allow::entries_named(&self.norm)
                    .iter()
                    .any(|e| matches!(e.id, "windows" | "defender" | "macos" | "openssh-server"))
        };
        !matches!(self.ident, Identity::Unverified) || !os_name()
    }
}

/// The processes of one sample.
#[derive(Default)]
pub(crate) struct Procs {
    /// Every process except SweepLoom and its descendants.
    pub list: Vec<Proc>,
    index: HashMap<ProcessKey, usize>,
}

impl Procs {
    /// Build from a snapshot. Records first sightings in `mem`.
    pub(crate) fn build(
        processes: &[ProcessSnapshot],
        places: &Places,
        mem: &mut Memory,
        self_pid: u32,
        now: SystemTime,
    ) -> Self {
        let mine = descendants(processes, self_pid);
        let mut procs = Self::default();
        for process in processes.iter().filter(|p| !mine.contains(&p.key)) {
            let proc = make(process, places, mem, now);
            procs.index.insert(proc.key, procs.list.len());
            procs.list.push(proc);
        }
        procs
    }

    /// One process by key.
    pub(crate) fn get(&self, key: ProcessKey) -> Option<&Proc> {
        self.index.get(&key).map(|&at| &self.list[at])
    }

    /// The live parent.
    pub(crate) fn parent(&self, proc: &Proc) -> Option<&Proc> {
        proc.parent.and_then(|key| self.get(key))
    }

    /// Direct children.
    pub(crate) fn children(&self, key: ProcessKey) -> impl Iterator<Item = &Proc> {
        self.list
            .iter()
            .filter(move |proc| proc.parent == Some(key))
    }

    /// A live process of this actor, the longest running first.
    pub(crate) fn by_actor(&self, actor_key: &str) -> Option<&Proc> {
        self.list
            .iter()
            .filter(|proc| proc.actor_key == actor_key)
            .max_by_key(|proc| proc.runtime)
    }

    /// The process as it is now, for an alert.
    pub(crate) fn card(&self, proc: &Proc) -> ProcessCard {
        let parent = self.parent(proc);
        ProcessCard {
            name: proc.name.clone(),
            pid: proc.key.pid,
            exe: proc.exe.clone(),
            command: super::redact::command(&proc.command),
            parent: parent.map(|parent| {
                let command = super::redact::command(&parent.command);
                (parent.name.clone(), parent.exe.clone(), command)
            }),
            grandparent: parent
                .and_then(|parent| self.parent(parent))
                .map(|grand| grand.name.clone()),
            started: proc.started,
            class: proc.class,
            identity: proc.ident.label(),
            decoded: super::decode::powershell(&proc.name, &proc.command)
                .map(|decoded| super::decode::shown(&decoded)),
        }
    }
}

/// SweepLoom's own process and every process whose parent chain reaches it.
fn descendants(processes: &[ProcessSnapshot], self_pid: u32) -> HashSet<ProcessKey> {
    let parent: HashMap<ProcessKey, Option<ProcessKey>> =
        processes.iter().map(|p| (p.key, p.parent)).collect();
    let roots: HashSet<ProcessKey> = processes
        .iter()
        .filter(|p| p.pid == self_pid)
        .map(|p| p.key)
        .collect();
    processes
        .iter()
        .map(|p| p.key)
        .filter(|key| {
            let mut at = Some(*key);
            for _ in 0..64 {
                match at {
                    Some(key) if roots.contains(&key) => return true,
                    Some(key) => at = parent.get(&key).copied().flatten(),
                    None => return false,
                }
            }
            false
        })
        .collect()
}

fn make(process: &ProcessSnapshot, places: &Places, mem: &mut Memory, now: SystemTime) -> Proc {
    let norm = places::norm_name(&process.name);
    // A process the OS would not let us read can report an empty path: no path.
    let exe = process
        .exe
        .as_deref()
        .filter(|exe| !exe.as_os_str().is_empty());
    let exe_c = exe.map(|exe| places.canon(exe));
    let ident = match &exe_c {
        Some(exe) => {
            let key = format!("{norm}|{exe}");
            match mem.idents.get(&key) {
                Some(ident) => *ident,
                None => {
                    let ident = allow::identity(&norm, Some(exe), places);
                    mem.idents.insert(key, ident);
                    ident
                }
            }
        }
        None => Identity::Unverified,
    };
    let sep = places.sep();
    let system = exe_c.as_deref().is_some_and(|exe| places.system(exe));
    let project = process.project.is_some();
    let dev_path = project
        || exe_c.as_deref().is_some_and(|exe| {
            places.dev_path(exe) || mem.roots.peek(places::parent(exe, sep)).copied() == Some(true)
        });
    let odd = !dev_path && exe_c.as_deref().is_some_and(|exe| places.odd_place(exe));
    let fresh = match &exe_c {
        // Build output is new on every build: it is not a new program.
        Some(exe)
            if !dev_path
                && !matches!(ident, Identity::Verified(_))
                && !places.install_root(exe) =>
        {
            let product = places::normalize_versions(places::parent(exe, sep), sep);
            mem.new_exe(exe, &product, now)
        }
        Some(exe) => {
            Memory::seen(&mut mem.exe_seen, exe, now);
            false
        }
        None => false,
    };
    let developer = matches!(
        process.safety_class,
        ProcessSafetyClass::DeveloperTool | ProcessSafetyClass::Agent
    );
    let command = process.command.join(" ");
    let actor = Actor {
        name: process.name.clone(),
        exe: exe.map(std::path::Path::to_path_buf),
    };
    Proc {
        key: process.key,
        cmd_l: command.to_lowercase(),
        command,
        cwd_c: process.cwd.as_deref().map(|cwd| places.canon(cwd)),
        parent: process.parent,
        started: process.started_at,
        runtime: process.runtime,
        class: process.safety_class,
        cpu: process.cpu_percent,
        write_delta: process.disk_write_delta,
        dev: developer && ident.is(group::DEV_TOOL),
        system,
        dev_path,
        odd,
        fresh,
        actor_key: places::actor_key(&actor, places.windows),
        ident,
        exe_c,
        exe: exe.map(std::path::Path::to_path_buf),
        norm,
        name: process.name.clone(),
    }
}
