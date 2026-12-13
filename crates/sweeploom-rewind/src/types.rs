//! Inputs, outputs and the replay seam. Plain data, no behavior.
//!
//! Types that carry process data have no `Debug` impl on purpose
//! (`tests_privacy.rs` scans for it).

use std::collections::HashMap;
use std::net::SocketAddr;
use std::sync::Arc;
use std::time::SystemTime;

use sweeploom_core::{
    LiveSession, NetProto, NetworkSnapshot, ProcessKey, SessionActivity, SessionId,
    SessionRecommendation,
};
use sweeploom_process::ProcessSnapshotSet;

/// How much a recorded sample covers.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum RecordKind {
    /// The full live sample.
    Full,
    /// A light sample taken for Watch or in the tray.
    Light,
}

/// One finished sample, offered by the sampler thread.
#[derive(Clone)]
pub struct Sample {
    /// The snapshot as sampled.
    pub snapshot: ProcessSnapshotSet,
    /// Full or light.
    pub kind: RecordKind,
    /// Taken while the window was hidden in the tray.
    pub hidden: bool,
    /// The clear count of the tap that offered it. The worker drops a sample
    /// when a clear has happened since.
    pub born: u64,
}

/// The UI's idle-clock score of one session.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct SessionScore {
    /// Session.
    pub id: SessionId,
    /// Activity class.
    pub activity: SessionActivity,
    /// Recommendation.
    pub recommendation: SessionRecommendation,
    /// Last observed activity.
    pub last_activity: Option<SystemTime>,
}

/// Scores of one Full sample, after the UI rescored it.
#[derive(Clone, Debug)]
pub struct ScoreNote {
    /// `captured_at` of the sample.
    pub at: SystemTime,
    /// One score per session.
    pub scores: Vec<SessionScore>,
}

/// Host meters at one moment.
#[derive(Clone, Copy, Debug, Default, PartialEq)]
pub struct HostAt {
    /// Receive bytes per second.
    pub rx_bps: Option<f32>,
    /// Transmit bytes per second.
    pub tx_bps: Option<f32>,
    /// GPU load percent.
    pub gpu_pct: Option<f32>,
}

/// Host meters that go with the sample taken at `at`.
#[derive(Clone, Copy, Debug)]
pub struct HostNote {
    /// `captured_at` of the sample.
    pub at: SystemTime,
    /// The meters.
    pub host: HostAt,
}

/// Alert severity as the bar shows it.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Level {
    /// Info or Low.
    Low,
    /// Medium.
    Medium,
    /// High.
    High,
}

/// A Watch alert that fired.
#[derive(Clone)]
pub struct AlertNote {
    /// When it first fired.
    pub at: SystemTime,
    /// Stable alert id.
    pub id: u64,
    /// Severity.
    pub level: Level,
    /// Title.
    pub title: Arc<str>,
}

/// Side information for the frame being recorded. Drained before each sample.
pub enum Note {
    /// Scores for a frame.
    Score(ScoreNote),
    /// Host meters for a frame.
    Host(HostNote),
    /// An alert.
    Alert(AlertNote),
    /// Attribution roots, sent when they change.
    Roots(Arc<sweeploom_session::AttributionRoots>),
}

/// Identity of one flow across frames.
#[derive(Clone, Copy, Hash, PartialEq, Eq)]
pub struct FlowId {
    /// Owning process.
    pub owner: ProcessKey,
    /// Protocol.
    pub proto: NetProto,
    /// Local address.
    pub local: SocketAddr,
    /// Remote address, when connected.
    pub remote: Option<SocketAddr>,
}

/// What the timeline knows about a flow's whole life, for replay restamping.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct FlowStamp {
    /// First frame that showed it.
    pub first_seen: SystemTime,
    /// Number in first-seen order, from 1.
    pub no: u32,
    /// Open in the first frame the timeline recorded.
    pub preexisting: bool,
}

/// One process of a frame, as the flow replay reads it.
pub struct NetSource<'a> {
    /// Process key.
    pub key: ProcessKey,
    /// Image name.
    pub name: &'a str,
    /// Its sockets.
    pub net: &'a NetworkSnapshot,
}

/// Rebuilds the GUI's flow history from recorded frames, on the worker.
pub trait NetReplay: Send + 'static {
    /// What a replay produces.
    type Out: Send + 'static;
    /// Begin from an empty state.
    fn start(&mut self);
    /// Fold one frame in.
    fn step(&mut self, at: SystemTime, procs: &mut dyn Iterator<Item = NetSource<'_>>);
    /// Clone out the result, restamped from the timeline's lifetimes.
    fn finish(&mut self, stamp: &dyn Fn(&FlowId) -> Option<FlowStamp>) -> Self::Out;
    /// A copy of the state so far, for a later replay to start from, with
    /// its cost in bytes. `None`: this replay keeps no checkpoints.
    fn checkpoint(&self) -> Option<(Box<dyn std::any::Any + Send>, usize)> {
        None
    }
    /// Go back to a state [`NetReplay::checkpoint`] gave. False when it is
    /// not one of this replay's.
    fn restore(&mut self, _saved: &(dyn std::any::Any + Send)) -> bool {
        false
    }
    /// Estimated heap bytes of the state so far.
    fn bytes(&self) -> usize {
        0
    }
}

/// Per-frame series of the 60 frames ending at the moment.
#[derive(Clone, Default, PartialEq)]
pub struct Tail {
    /// Whole-machine CPU percent.
    pub cpu: Vec<f32>,
    /// Per-core series, OS order.
    pub cores: Vec<Vec<f32>>,
    /// Network bytes per second, receive plus transmit.
    pub net: Vec<f32>,
    /// GPU percent.
    pub gpu: Vec<f32>,
}

/// One process over the 300 s before the moment.
#[derive(Clone, Default, PartialEq)]
pub struct ProcTail {
    /// Up to `TAIL_SPARK` CPU points ending at the moment.
    pub spark: Vec<f32>,
    /// CPU at the moment.
    pub cpu_now: f32,
    /// Mean CPU over the frames it was present in.
    pub avg_5m: f32,
    /// Largest resident size seen.
    pub peak_rss: u64,
    /// Frames it was present in.
    pub samples: u32,
}

/// A past moment, ready to display. Built on the worker.
pub struct Moment<N> {
    /// The request it answers.
    pub seq: u64,
    /// Time of the frame (snapped to a recorded sample).
    pub at: SystemTime,
    /// Full or light.
    pub kind: RecordKind,
    /// The processes as they were.
    pub snapshot: ProcessSnapshotSet,
    /// The sessions as they were.
    pub sessions: Vec<LiveSession>,
    /// Host meters.
    pub host: HostAt,
    /// Series ending at the moment.
    pub tail: Tail,
    /// One entry per process of `snapshot`.
    pub procs: HashMap<ProcessKey, ProcTail>,
    /// The replayed network state.
    pub net: N,
}
