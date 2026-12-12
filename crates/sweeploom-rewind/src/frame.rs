//! One recorded frame in decoded form, and the two conversions around it.
//!
//! A frame keeps the grouped snapshot as sampled, the session shapes (which
//! processes form which session) and the scores. Session sums are not stored:
//! [`sessions_of`] rebuilds them with `build_session`, so a past session is
//! computed by the same code as a live one.

use std::collections::HashMap;
use std::mem::size_of;
use std::time::SystemTime;

use sweeploom_core::{LiveSession, NetFlow, ProcessKey, ProcessSnapshot, SessionId, SessionKind};
use sweeploom_process::ProcessSnapshotSet;
use sweeploom_session::{AttributionRoots, build_session, sessions_from_snapshot};

use crate::{HostAt, RecordKind, Sample, SessionScore};

/// Which processes form one session.
#[derive(Clone)]
pub struct Shape {
    /// Session id.
    pub id: SessionId,
    /// Kind.
    pub kind: SessionKind,
    /// Members, root first.
    pub members: Vec<ProcessKey>,
}

/// The last score the UI sent for each session.
pub type LastScores = HashMap<SessionId, SessionScore>;

/// A recorded frame.
#[derive(Clone)]
pub struct FrameIn {
    /// Sample time.
    pub at: SystemTime,
    /// Full or light.
    pub kind: RecordKind,
    /// Taken while hidden in the tray.
    pub hidden: bool,
    /// Processes (attributed, with session ids) and host totals.
    pub snapshot: ProcessSnapshotSet,
    /// Session shapes.
    pub shapes: Vec<Shape>,
    /// One score per shape, same order.
    pub scores: Vec<SessionScore>,
    /// Host meters, once their note arrived.
    pub host: HostAt,
}

impl FrameIn {
    /// Group `sample` with `roots`. A light frame carries the last UI score of
    /// each session it still has; a full frame starts from the worker's own.
    #[must_use]
    pub fn from_sample(sample: Sample, roots: &AttributionRoots, last: &LastScores) -> Self {
        let mut snapshot = sample.snapshot;
        let sessions = sessions_from_snapshot(&mut snapshot, roots);
        let shapes = sessions
            .iter()
            .map(|session| Shape {
                id: session.id,
                kind: session.kind,
                members: session.processes.clone(),
            })
            .collect();
        let scores = sessions
            .iter()
            .map(|session| {
                let own = SessionScore {
                    id: session.id,
                    activity: session.activity,
                    recommendation: session.recommendation,
                    last_activity: session.observed_last_activity,
                };
                match (sample.kind, last.get(&session.id)) {
                    (RecordKind::Light, Some(carried)) => *carried,
                    _ => own,
                }
            })
            .collect();
        Self {
            at: snapshot.captured_at,
            kind: sample.kind,
            hidden: sample.hidden,
            snapshot,
            shapes,
            scores,
            host: HostAt::default(),
        }
    }

    /// Replace the scores of the sessions `scores` names.
    pub fn apply_scores(&mut self, scores: &[SessionScore]) {
        for (slot, shape) in self.scores.iter_mut().zip(&self.shapes) {
            if let Some(score) = scores.iter().find(|score| score.id == shape.id) {
                *slot = *score;
            }
        }
    }

    /// Estimated heap bytes, strings included.
    #[must_use]
    pub fn approx_bytes(&self) -> usize {
        let processes: usize = self.snapshot.processes.iter().map(process_bytes).sum();
        let shapes: usize = self
            .shapes
            .iter()
            .map(|shape| size_of::<Shape>() + shape.members.len() * size_of::<ProcessKey>())
            .sum();
        size_of::<Self>()
            + processes
            + shapes
            + self.scores.len() * size_of::<SessionScore>()
            + self.snapshot.cpu.cores.len() * size_of::<f32>()
    }
}

fn process_bytes(process: &ProcessSnapshot) -> usize {
    let path =
        |path: &Option<std::path::PathBuf>| path.as_ref().map_or(0, |path| path.as_os_str().len());
    let command: usize = process.command.iter().map(|part| part.len() + 24).sum();
    let net = &process.network;
    let flows: usize = net
        .flows
        .iter()
        .map(|flow: &NetFlow| size_of::<NetFlow>() + flow.host.len())
        .sum();
    let peers: usize = net.peers.iter().map(|peer| 96 + peer.host.len()).sum();
    let strings: usize = net
        .remotes
        .iter()
        .chain(&net.links)
        .map(|s| s.len() + 24)
        .sum();
    size_of::<ProcessSnapshot>()
        + process.name.len()
        + path(&process.exe)
        + path(&process.cwd)
        + command
        + flows
        + peers
        + strings
}

/// The sessions of `frame`: sums rebuilt from the members, scores overlaid.
#[must_use]
pub fn sessions_of(frame: &FrameIn) -> Vec<LiveSession> {
    let by_key: HashMap<ProcessKey, &ProcessSnapshot> = frame
        .snapshot
        .processes
        .iter()
        .map(|process| (process.key, process))
        .collect();
    frame
        .shapes
        .iter()
        .zip(&frame.scores)
        .map(|(shape, score)| {
            let mut session = build_session(shape.id, shape.kind, &shape.members, &by_key);
            session.activity = score.activity;
            session.recommendation = score.recommendation;
            session.observed_last_activity = score.last_activity;
            session
        })
        .collect()
}

/// The snapshot and sessions a view draws for `frame`.
#[must_use]
pub fn to_moment(frame: &FrameIn) -> (ProcessSnapshotSet, Vec<LiveSession>) {
    (frame.snapshot.clone(), sessions_of(frame))
}
