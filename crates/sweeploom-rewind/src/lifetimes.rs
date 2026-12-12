//! First and last sighting of every process, session and flow in the window.

use std::collections::HashMap;
use std::sync::Arc;
use std::time::SystemTime;

use sweeploom_core::{NetState, ProcessKey, SessionId};

use crate::frame::FrameIn;
use crate::{FlowId, FlowStamp, Presence, Subject};

#[derive(Clone)]
struct Life {
    first: SystemTime,
    last: SystemTime,
    no: u32,
    /// Kept for the ghost rows; one allocation per thing, at first sight.
    label: Arc<str>,
}

/// Lifetimes within the window. Pruned with the oldest kept frame.
#[derive(Default)]
pub struct Lifetimes {
    procs: HashMap<ProcessKey, Life>,
    sessions: HashMap<SessionId, Life>,
    flows: HashMap<FlowId, Life>,
    next_flow: u32,
    start: Option<SystemTime>,
}

fn touch<K: std::hash::Hash + Eq + Copy>(
    map: &mut HashMap<K, Life>,
    key: K,
    at: SystemTime,
    no: &mut u32,
    label: impl FnOnce() -> Arc<str>,
) {
    match map.get_mut(&key) {
        Some(life) => life.last = at,
        None => {
            *no += 1;
            map.insert(
                key,
                Life {
                    first: at,
                    last: at,
                    no: *no,
                    label: label(),
                },
            );
        }
    }
}

impl Lifetimes {
    /// Fold one frame in.
    pub fn observe(&mut self, frame: &FrameIn) {
        let at = frame.at;
        self.start.get_or_insert(at);
        let mut unused = 0;
        for process in &frame.snapshot.processes {
            touch(&mut self.procs, process.key, at, &mut unused, || {
                Arc::from(process.name.as_str())
            });
            for flow in &process.network.flows {
                if flow.remote.is_none()
                    && !matches!(flow.state, NetState::Listen | NetState::Bound)
                {
                    continue;
                }
                let id = FlowId {
                    owner: process.key,
                    proto: flow.proto,
                    local: flow.local,
                    remote: flow.remote,
                };
                touch(&mut self.flows, id, at, &mut self.next_flow, || {
                    Arc::from(flow.host.as_str())
                });
            }
        }
        for shape in &frame.shapes {
            touch(&mut self.sessions, shape.id, at, &mut unused, || {
                Arc::from(shape.kind.label())
            });
        }
    }

    /// Forget what ended before `oldest`.
    pub fn prune(&mut self, oldest: SystemTime) {
        self.procs.retain(|_, life| life.last >= oldest);
        self.sessions.retain(|_, life| life.last >= oldest);
        self.flows.retain(|_, life| life.last >= oldest);
    }

    /// Forget everything.
    pub fn clear(&mut self) {
        *self = Self::default();
    }

    fn life(&self, subject: &Subject) -> Option<&Life> {
        match subject {
            Subject::Process(key) => self.procs.get(key),
            Subject::Session(id) => self.sessions.get(id),
            Subject::Flow(id) => self.flows.get(id),
            Subject::Alert(_) | Subject::None => None,
        }
    }

    /// Name of `subject` as first seen.
    #[must_use]
    pub fn label(&self, subject: &Subject) -> Option<Arc<str>> {
        self.life(subject).map(|life| life.label.clone())
    }

    /// First and last sighting of `subject`.
    #[must_use]
    pub fn span(&self, subject: &Subject) -> Option<(SystemTime, SystemTime)> {
        self.life(subject).map(|life| (life.first, life.last))
    }

    /// Whether `subject` existed at `at`.
    #[must_use]
    pub fn presence(&self, subject: &Subject, at: SystemTime) -> Presence {
        match self.life(subject) {
            None => Presence::Unknown,
            Some(life) if at < life.first => Presence::NotYet { from: life.first },
            Some(life) if at > life.last => Presence::Gone { at: life.last },
            Some(_) => Presence::Present,
        }
    }

    /// The whole-life facts the flow replay restamps from.
    #[must_use]
    pub fn flow_stamp(&self, id: &FlowId) -> Option<FlowStamp> {
        let life = self.flows.get(id)?;
        Some(FlowStamp {
            first_seen: life.first,
            no: life.no,
            preexisting: Some(life.first) == self.start,
        })
    }

    /// Estimated heap bytes.
    #[must_use]
    pub fn bytes(&self) -> usize {
        self.procs.len() * 64 + self.sessions.len() * 48 + self.flows.len() * 140
    }
}
