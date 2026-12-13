//! Interned per-process, per-flow and per-session values with garbage
//! collection. Strings are stored once per process lifetime, never per frame.
//!
//! Every entry remembers the newest frame that used it. After an eviction,
//! entries that no kept frame uses are freed. Chunks always start with a
//! keyframe that names every present process and flow, so a kept frame never
//! points at a freed entry.

use std::collections::HashMap;
use std::hash::{DefaultHasher, Hash, Hasher};
use std::mem::size_of;
use std::path::Path;
use std::sync::Arc;
use std::time::SystemTime;

use sweeploom_core::{
    NetFlow, NetState, NetworkSnapshot, ProcessKey, ProcessSafetyClass, ProcessSnapshot,
    ProjectAttribution, Recommendation, SessionActivity,
};

use crate::FlowId;
use crate::frame::Shape;
use crate::legacy::{Legacy, content_hash, decision_hash, derive_legacy};
use crate::slots::{Palette, Slots};

/// What a process keeps for its whole life. A change of parent, path or
/// command makes a new revision.
pub(crate) struct ProcStatic {
    pub key: ProcessKey,
    pub pid: u32,
    pub parent: Option<ProcessKey>,
    pub name: Arc<str>,
    pub exe: Option<Arc<Path>>,
    pub cwd: Option<Arc<Path>>,
    pub command: Arc<[String]>,
    pub started_at: Option<SystemTime>,
    pub safety_class: ProcessSafetyClass,
}

impl ProcStatic {
    fn of(p: &ProcessSnapshot) -> Self {
        Self {
            key: p.key,
            pid: p.pid,
            parent: p.parent,
            name: Arc::from(p.name.as_str()),
            exe: p.exe.as_deref().map(Arc::from),
            cwd: p.cwd.as_deref().map(Arc::from),
            command: Arc::from(p.command.as_slice()),
            started_at: p.started_at,
            safety_class: p.safety_class,
        }
    }

    fn matches(&self, p: &ProcessSnapshot) -> bool {
        self.pid == p.pid
            && self.parent == p.parent
            && self.started_at == p.started_at
            && self.safety_class == p.safety_class
            && *self.name == *p.name
            && self.exe.as_deref() == p.exe.as_deref()
            && self.cwd.as_deref() == p.cwd.as_deref()
            && *self.command == *p.command
    }

    fn bytes(&self) -> usize {
        let path = |p: &Option<Arc<Path>>| p.as_ref().map_or(0, |p| p.as_os_str().len() + 16);
        size_of::<Self>()
            + self.name.len()
            + path(&self.exe)
            + path(&self.cwd)
            + self
                .command
                .iter()
                .map(|part| part.len() + size_of::<String>())
                .sum::<usize>()
    }
}

/// What a flow keeps while its address, host name and link stay the same.
pub(crate) struct FlowStatic {
    pub id: FlowId,
    pub inbound: bool,
    pub host: Arc<str>,
    pub link: Option<Arc<str>>,
}

impl FlowStatic {
    fn matches(&self, flow: &NetFlow) -> bool {
        self.inbound == flow.inbound
            && *self.host == *flow.host
            && self.link.as_deref() == flow.link.as_deref()
    }

    fn bytes(&self) -> usize {
        size_of::<Self>() + self.host.len() + self.link.as_ref().map_or(0, |l| l.len())
    }
}

/// Bytes a map entry costs beyond its key and value.
const MAP_SLACK: usize = 16;

/// All dictionaries of the encoded store.
#[derive(Default)]
pub(crate) struct Dict {
    pub procs: Slots<ProcStatic>,
    proc_map: HashMap<ProcessKey, u32>,
    pub flows: Slots<FlowStatic>,
    flow_map: HashMap<FlowId, u32>,
    pub shapes: Slots<Shape>,
    shape_map: HashMap<u64, Vec<u32>>,
    pub legacy: Slots<Legacy>,
    legacy_map: HashMap<u64, Vec<u32>>,
    /// Per process: the decision hash and the legacy field it gave.
    decisions: HashMap<ProcessKey, (u64, u64)>,
    pub projects: Palette<ProjectAttribution>,
    pub states: Palette<NetState>,
    pub classes: Palette<(SessionActivity, Recommendation)>,
    heap: usize,
}

fn shape_hash(shape: &Shape) -> u64 {
    let mut h = DefaultHasher::new();
    (shape.id, shape.kind, &shape.members).hash(&mut h);
    h.finish()
}

impl Dict {
    /// The static id of `p`, interned when new or changed.
    pub(crate) fn proc_id(&mut self, p: &ProcessSnapshot, serial: u32) -> u32 {
        if let Some(&id) = self.proc_map.get(&p.key)
            && self.procs.get(id).is_some_and(|entry| entry.matches(p))
        {
            self.procs.touch(id, serial);
            return id;
        }
        let entry = ProcStatic::of(p);
        self.heap += entry.bytes();
        let id = self.procs.add(entry, serial);
        self.proc_map.insert(p.key, id);
        id
    }

    /// The static id of `flow` of process `owner`.
    pub(crate) fn flow_id(&mut self, owner: ProcessKey, flow: &NetFlow, serial: u32) -> u32 {
        let id = FlowId {
            owner,
            proto: flow.proto,
            local: flow.local,
            remote: flow.remote,
        };
        if let Some(&found) = self.flow_map.get(&id)
            && self.flows.get(found).is_some_and(|entry| entry.matches(flow))
        {
            self.flows.touch(found, serial);
            return found;
        }
        let entry = FlowStatic {
            id,
            inbound: flow.inbound,
            host: Arc::from(flow.host.as_str()),
            link: flow.link.as_deref().map(Arc::from),
        };
        self.heap += entry.bytes();
        let fid = self.flows.add(entry, serial);
        self.flow_map.insert(id, fid);
        fid
    }

    /// The id of a session shape, by content.
    pub(crate) fn shape_id(&mut self, shape: &Shape, serial: u32) -> u32 {
        let hash = shape_hash(shape);
        let ids = self.shape_map.entry(hash).or_default();
        for &id in ids.iter() {
            if self.shapes.get(id).is_some_and(|s| {
                s.id == shape.id && s.kind == shape.kind && s.members == shape.members
            }) {
                self.shapes.touch(id, serial);
                return id;
            }
        }
        self.heap += size_of::<Shape>() + shape.members.len() * size_of::<ProcessKey>();
        let id = self.shapes.add(shape.clone(), serial);
        ids.push(id);
        id
    }

    /// The legacy field of a process: 0 when its flows give back the
    /// summary, else an interned summary's id plus one.
    pub(crate) fn legacy_of(&mut self, key: ProcessKey, net: &NetworkSnapshot, serial: u32) -> u64 {
        let hash = decision_hash(net);
        if let Some(&(seen, field)) = self.decisions.get(&key)
            && seen == hash
            && (field == 0 || self.legacy.get(field as u32 - 1).is_some())
        {
            if field > 0 {
                self.legacy.touch(field as u32 - 1, serial);
            }
            return field;
        }
        let field = if derive_legacy(&net.flows).matches(net) {
            0
        } else {
            u64::from(self.intern_legacy(Legacy::of(net), serial)) + 1
        };
        self.decisions.insert(key, (hash, field));
        field
    }

    fn intern_legacy(&mut self, legacy: Legacy, serial: u32) -> u32 {
        let hash = content_hash(&legacy);
        let ids = self.legacy_map.entry(hash).or_default();
        for &id in ids.iter() {
            if self.legacy.get(id).is_some_and(|l| *l == legacy) {
                self.legacy.touch(id, serial);
                return id;
            }
        }
        self.heap += legacy.bytes();
        let id = self.legacy.add(legacy, serial);
        ids.push(id);
        id
    }

    /// Free every entry no frame from `floor` (a serial) on uses.
    pub(crate) fn collect(&mut self, floor: u32) {
        let mut freed = 0;
        let proc_map = &mut self.proc_map;
        self.procs.collect(floor, |id, entry| {
            freed += entry.bytes();
            if proc_map.get(&entry.key) == Some(&id) {
                proc_map.remove(&entry.key);
            }
        });
        let flow_map = &mut self.flow_map;
        self.flows.collect(floor, |id, entry| {
            freed += entry.bytes();
            if flow_map.get(&entry.id) == Some(&id) {
                flow_map.remove(&entry.id);
            }
        });
        let shape_map = &mut self.shape_map;
        self.shapes.collect(floor, |id, shape| {
            freed += size_of::<Shape>() + shape.members.len() * size_of::<ProcessKey>();
            forget(shape_map, shape_hash(shape), id);
        });
        let legacy_map = &mut self.legacy_map;
        let mut gone = Vec::new();
        self.legacy.collect(floor, |id, legacy| {
            freed += legacy.bytes();
            forget(legacy_map, content_hash(legacy), id);
            gone.push(u64::from(id) + 1);
        });
        self.heap = self.heap.saturating_sub(freed);
        let procs = &self.proc_map;
        self.decisions
            .retain(|key, (_, field)| procs.contains_key(key) && !gone.contains(field));
    }

    /// Estimated heap bytes of every table and entry.
    pub(crate) fn bytes(&self) -> usize {
        self.heap
            + self.procs.table_bytes()
            + self.flows.table_bytes()
            + self.shapes.table_bytes()
            + self.legacy.table_bytes()
            + self.proc_map.capacity() * (size_of::<(ProcessKey, u32)>() + MAP_SLACK)
            + self.flow_map.capacity() * (size_of::<(FlowId, u32)>() + MAP_SLACK)
            + (self.shape_map.capacity() + self.legacy_map.capacity()) * (32 + MAP_SLACK)
            + self.decisions.capacity() * (size_of::<(ProcessKey, (u64, u64))>() + MAP_SLACK)
    }

    /// Entries held, for tests: processes, flows, shapes, legacy blocks.
    #[cfg(test)]
    pub(crate) fn counts(&self) -> [usize; 4] {
        [
            self.procs.len(),
            self.flows.len(),
            self.shapes.len(),
            self.legacy.len(),
        ]
    }

    /// The oldest "last used" serial of any entry, for tests.
    #[cfg(test)]
    pub(crate) fn oldest_use(&self) -> Option<u32> {
        let procs = self.procs.iter().filter_map(|(id, _)| self.procs.last_used(id));
        let flows = self.flows.iter().filter_map(|(id, _)| self.flows.last_used(id));
        procs.chain(flows).min()
    }
}

fn forget(map: &mut HashMap<u64, Vec<u32>>, hash: u64, id: u32) {
    if let Some(ids) = map.get_mut(&hash) {
        ids.retain(|&other| other != id);
        if ids.is_empty() {
            map.remove(&hash);
        }
    }
}
