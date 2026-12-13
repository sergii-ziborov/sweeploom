//! Process ancestry that outlives the parents. Each sample records every
//! process with its parent; a process whose parent has since exited keeps the
//! parent it was seen with. A parent that started after its child is a stranger
//! that got a reused pid, and is never taken for the parent.

use std::collections::HashMap;
use std::path::PathBuf;
use std::time::{Duration, SystemTime};

use sweeploom_core::{ProcessKey, ProcessSnapshot};

use super::allow::Identity;
use super::memory::ms;
use super::procs::Procs;

/// How long an exited process stays in the lineage.
const KEEP: Duration = Duration::from_secs(30 * 60);
/// Processes kept at most.
const CAP: usize = 6000;
/// Links walked at most.
pub(crate) const DEPTH: usize = 12;

/// One process as Watch last saw it.
#[derive(Clone, Debug)]
pub(crate) struct Node {
    /// Image name.
    pub name: String,
    /// Executable.
    pub exe: Option<PathBuf>,
    /// Canonical executable.
    pub exe_c: Option<String>,
    /// Working folder.
    pub cwd: Option<PathBuf>,
    /// Canonical working folder.
    pub cwd_c: Option<String>,
    /// Parent, as last seen alive with it.
    pub parent: Option<ProcessKey>,
    /// Agent or tool kind, from the Sessions detectors.
    pub tool: Option<&'static str>,
    /// A whole agent session (Claude Code, Codex, VS Code), not a helper tool.
    pub top: bool,
    /// Identity by name and folder.
    pub ident: Identity,
    /// An OS program by path.
    pub system: bool,
    /// Running at the last sample.
    pub alive: bool,
    /// Last sample that saw it, unix ms.
    pub last_ms: u64,
}

/// Every process seen recently, live or exited.
#[derive(Default)]
pub(crate) struct Lineage {
    nodes: HashMap<ProcessKey, Node>,
}

/// A parent candidate that started after the child is not its parent.
pub(crate) fn plausible(parent: ProcessKey, child: ProcessKey) -> bool {
    let (p, c) = (parent.started_at_unix_ms, child.started_at_unix_ms);
    parent != child && (p == 0 || c == 0 || p <= c)
}

impl Lineage {
    /// Record one sample. `procs` holds identity and places of the same sample.
    pub(crate) fn record(&mut self, processes: &[ProcessSnapshot], procs: &Procs, now: SystemTime) {
        let now_ms = ms(now);
        for node in self.nodes.values_mut() {
            node.alive = false;
        }
        for process in processes {
            let Some(proc) = procs.get(process.key) else {
                continue;
            };
            let parent = process.parent.filter(|p| plausible(*p, process.key));
            match self.nodes.get_mut(&process.key) {
                Some(node) => {
                    node.alive = true;
                    node.last_ms = now_ms;
                    node.parent = parent.or(node.parent);
                    node.cwd_c = proc.cwd_c.clone().or(node.cwd_c.take());
                }
                None => {
                    let (tool, top) = super::origin::tool_of(process, proc.ident)
                        .map_or((None, false), |(tool, top)| (Some(tool), top));
                    self.nodes.insert(
                        process.key,
                        Node {
                            name: process.name.clone(),
                            exe: proc.exe.clone(),
                            exe_c: proc.exe_c.clone(),
                            cwd: process.cwd.clone(),
                            cwd_c: proc.cwd_c.clone(),
                            parent,
                            tool,
                            top,
                            ident: proc.ident,
                            system: proc.system,
                            alive: true,
                            last_ms: now_ms,
                        },
                    );
                }
            }
        }
        self.prune(now_ms);
    }

    fn prune(&mut self, now_ms: u64) {
        let keep = u64::try_from(KEEP.as_millis()).unwrap_or(u64::MAX);
        self.nodes
            .retain(|_, node| node.alive || now_ms.saturating_sub(node.last_ms) <= keep);
        if self.nodes.len() > CAP {
            let mut dead: Vec<(u64, ProcessKey)> = (self.nodes.iter())
                .filter(|(_, node)| !node.alive)
                .map(|(key, node)| (node.last_ms, *key))
                .collect();
            dead.sort_unstable();
            for (_, key) in dead.iter().take(self.nodes.len() - CAP) {
                self.nodes.remove(key);
            }
        }
    }

    /// `key` and its ancestors, the process first. Stops at an unknown parent,
    /// a loop, or [`DEPTH`] links.
    pub(crate) fn chain(&self, key: ProcessKey) -> Vec<(ProcessKey, &Node)> {
        let mut out: Vec<(ProcessKey, &Node)> = Vec::new();
        let mut at = Some(key);
        while let Some(here) = at {
            if out.len() >= DEPTH || out.iter().any(|(seen, _)| *seen == here) {
                break;
            }
            let Some(node) = self.nodes.get(&here) else {
                break;
            };
            out.push((here, node));
            at = node.parent.filter(|parent| plausible(*parent, here));
        }
        out
    }

    /// Processes known, live and exited.
    #[cfg(test)]
    pub(crate) fn len(&self) -> usize {
        self.nodes.len()
    }
}
