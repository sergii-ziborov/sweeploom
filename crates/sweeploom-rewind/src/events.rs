//! Events derived by diffing consecutive frames, at 1-s timing in every tier.

use std::collections::{HashMap, HashSet};
use std::sync::Arc;
use std::time::SystemTime;

use sweeploom_core::{NetProto, ProcessKey, SessionId, SessionKind};

use crate::frame::FrameIn;
use crate::publish::ChunkBuf;
use crate::{AlertNote, EVENT_CAP, Event, EventKind, FlowId, Subject, unix_ms};

/// Ports from here up are ephemeral; an unconnected UDP socket there is a client.
const EPHEMERAL_FROM: u16 = 32768;
/// Alerts with the same id inside this window share one event.
const ALERT_FOLD_MS: u64 = 60_000;

#[derive(Default)]
struct Prev {
    procs: HashSet<ProcessKey>,
    listeners: HashSet<FlowId>,
    sessions: HashSet<SessionId>,
}

/// The event ring and the state needed to derive events from frames.
pub struct EventLog {
    buf: ChunkBuf<Event>,
    prev: Option<Prev>,
    labels: HashMap<FlowId, Arc<str>>,
    session_labels: HashMap<SessionId, Arc<str>>,
}

impl EventLog {
    /// An empty log.
    #[must_use]
    pub fn new() -> Self {
        Self {
            buf: ChunkBuf::new(128),
            prev: None,
            labels: HashMap::new(),
            session_labels: HashMap::new(),
        }
    }

    /// The ring.
    #[must_use]
    pub fn buf(&self) -> &ChunkBuf<Event> {
        &self.buf
    }

    /// Drop events older than `ms`.
    pub fn prune_before(&mut self, ms: u64) {
        self.buf.drop_before(ms);
    }

    /// Forget everything, including what the next frame is compared with.
    pub fn clear(&mut self) {
        self.buf.clear();
        self.prev = None;
        self.labels.clear();
        self.session_labels.clear();
    }

    /// Forget only what the next frame is compared with, after a gap.
    pub fn forget_previous(&mut self) {
        self.prev = None;
    }

    fn push(&mut self, event: Event) {
        self.buf.push(event);
        self.buf.cap_len(EVENT_CAP);
    }

    /// A marker without a subject.
    pub fn mark(&mut self, at: SystemTime, kind: EventKind, label: &str, count: u16) {
        self.push(Event {
            at_ms: unix_ms(at),
            kind,
            subject: Subject::None,
            label: Arc::from(label),
            count,
        });
    }

    /// A Watch alert. The same id within a minute bumps the count.
    pub fn alert(&mut self, note: &AlertNote) {
        let at_ms = unix_ms(note.at);
        let found = self.buf.tail_mut().iter_mut().rev().find(|event| {
            event.subject == Subject::Alert(note.id) && at_ms.abs_diff(event.at_ms) <= ALERT_FOLD_MS
        });
        if let Some(event) = found {
            event.count = event.count.saturating_add(1);
            return;
        }
        self.push(Event {
            at_ms,
            kind: EventKind::Alert(note.level),
            subject: Subject::Alert(note.id),
            label: note.title.clone(),
            count: 1,
        });
    }

    /// Diff `frame` against the one before it. The first frame makes no events.
    pub fn observe(&mut self, frame: &FrameIn) {
        let at_ms = unix_ms(frame.at);
        let now = Prev {
            procs: frame.snapshot.processes.iter().map(|p| p.key).collect(),
            listeners: self.listeners(frame),
            sessions: frame.shapes.iter().map(|shape| shape.id).collect(),
        };
        if let Some(prev) = self.prev.take() {
            let churn = now.procs.difference(&prev.procs).count()
                + prev.procs.difference(&now.procs).count();
            if churn > 0 {
                self.mark_at(
                    at_ms,
                    EventKind::Churn,
                    "Processes started or exited",
                    churn,
                );
            }
            self.session_events(frame, &prev, &now);
            self.listener_events(at_ms, &prev, &now);
        }
        self.labels.retain(|id, _| now.listeners.contains(id));
        self.prev = Some(now);
        // A session already running in the first frame has a label from its first sighting.
        for shape in frame.shapes.iter().filter(|shape| eventful(shape.kind)) {
            self.session_labels
                .entry(shape.id)
                .or_insert_with(|| Arc::from(shape.kind.label()));
        }
    }

    fn mark_at(&mut self, at_ms: u64, kind: EventKind, label: &str, count: usize) {
        self.push(Event {
            at_ms,
            kind,
            subject: Subject::None,
            label: Arc::from(label),
            count: u16::try_from(count).unwrap_or(u16::MAX),
        });
    }

    fn listeners(&mut self, frame: &FrameIn) -> HashSet<FlowId> {
        let mut out = HashSet::new();
        for process in &frame.snapshot.processes {
            for flow in &process.network.flows {
                let listener = flow.remote.is_none()
                    && (flow.proto == NetProto::Tcp || flow.local.port() < EPHEMERAL_FROM);
                if !listener {
                    continue;
                }
                let id = FlowId {
                    owner: process.key,
                    proto: flow.proto,
                    local: flow.local,
                    remote: None,
                };
                self.labels.entry(id).or_insert_with(|| {
                    Arc::from(format!(
                        "Port {} \u{b7} {}",
                        flow.local.port(),
                        process.name
                    ))
                });
                out.insert(id);
            }
        }
        out
    }

    fn listener_events(&mut self, at_ms: u64, prev: &Prev, now: &Prev) {
        for id in now.listeners.difference(&prev.listeners) {
            self.flow_event(at_ms, EventKind::ListenOpen, *id);
        }
        for id in prev.listeners.difference(&now.listeners) {
            self.flow_event(at_ms, EventKind::ListenClose, *id);
        }
    }

    fn flow_event(&mut self, at_ms: u64, kind: EventKind, id: FlowId) {
        let label = self
            .labels
            .get(&id)
            .cloned()
            .unwrap_or_else(|| Arc::from("Port"));
        self.push(Event {
            at_ms,
            kind,
            subject: Subject::Flow(id),
            label,
            count: 1,
        });
    }

    fn session_events(&mut self, frame: &FrameIn, prev: &Prev, now: &Prev) {
        let at_ms = unix_ms(frame.at);
        for shape in &frame.shapes {
            if !eventful(shape.kind) {
                continue;
            }
            if !prev.sessions.contains(&shape.id) {
                let root = shape
                    .members
                    .first()
                    .and_then(|key| frame.snapshot.processes.iter().find(|p| p.key == *key));
                let label: Arc<str> =
                    Arc::from(root.map_or(shape.kind.label(), |p| p.name.as_str()));
                self.session_labels.insert(shape.id, label.clone());
                self.push(session_event(
                    at_ms,
                    EventKind::SessionStart,
                    shape.id,
                    label,
                ));
            }
        }
        for id in prev.sessions.difference(&now.sessions) {
            if let Some(label) = self.session_labels.remove(id) {
                self.push(session_event(at_ms, EventKind::SessionEnd, *id, label));
            }
        }
    }
}

impl Default for EventLog {
    fn default() -> Self {
        Self::new()
    }
}

fn eventful(kind: SessionKind) -> bool {
    kind.is_known_dev() || kind == SessionKind::Browser
}

fn session_event(at_ms: u64, kind: EventKind, id: SessionId, label: Arc<str>) -> Event {
    Event {
        at_ms,
        kind,
        subject: Subject::Session(id),
        label,
        count: 1,
    }
}
