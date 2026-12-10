//! Plans and the helper protocol types. Frozen contract (Disks P0), part of the operation
//! types of section 4 of the spec.

use serde::{Deserialize, Serialize};

use crate::model::{Extent, PartKind};
use crate::model_more::Analysis;
use crate::model_ops::{Block, Check, OpKind, Target};

/// One segment of a before/after bar.
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
pub struct BarPart {
    /// Where it sits.
    pub extent: Extent,
    /// What it is.
    pub kind: PartKind,
    /// Text for the segment, such as "C: Windows".
    pub title: String,
    /// Used share 0 to 1; `None` when unknown or not a volume.
    pub used: Option<f32>,
    /// This segment changes.
    pub changed: bool,
    /// The Windows volume.
    pub boot: bool,
}

/// What the dialog shows before the user confirms.
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
pub struct Plan {
    /// The operation.
    pub op: OpKind,
    /// What it acts on.
    pub target: Target,
    /// The disk bar now.
    pub before: Vec<BarPart>,
    /// The disk bar after.
    pub after: Vec<BarPart>,
    /// Checks and whether each passed.
    pub checks: Vec<Check>,
    /// Used bytes the operation destroys, for the warning box.
    pub erases: Option<u64>,
    /// What the user must type.
    pub token: Option<String>,
    /// Fingerprint of the disk layout the plan was made on.
    pub fingerprint: String,
    /// The operation can be cancelled while it runs.
    pub cancellable: bool,
}

/// What the GUI hands to the elevated helper (base64url JSON on its command line).
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct OpRequest {
    /// Protocol version, 1.
    pub v: u32,
    /// 32 hex characters, random.
    pub id: String,
    /// The operation.
    pub op: OpKind,
    /// What it acts on.
    pub target: Target,
    /// Fingerprint the plan was made on.
    pub fingerprint: String,
    /// What the user typed.
    pub token: String,
    /// Unix milliseconds when the request was made.
    pub issued_ms: u64,
    /// Pipe name the helper creates.
    pub pipe: String,
    /// SID of the user who asked.
    pub client_sid: String,
    /// Process id of the GUI.
    pub client_pid: u32,
}

/// Phase of a running operation.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash, Serialize, Deserialize)]
pub enum Phase {
    /// Waiting for the permission prompt.
    Permission,
    /// The helper re-reads and re-checks.
    Recheck,
    /// Testing the volume lock.
    Lock,
    /// Doing the work.
    Run,
    /// Reading the result back.
    Verify,
}

/// Events from the helper (or the fake runner) to the GUI. Done carries a whole analysis on
/// Analyze runs, which is the contract of section 4; one event is alive at a time.
#[allow(clippy::large_enum_variant)]
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
pub enum OpEvent {
    /// The permission prompt was cancelled.
    Declined,
    /// The helper started.
    Hello {
        /// Helper process id.
        pid: u32,
    },
    /// A phase began.
    Phase(Phase),
    /// Progress, when the tool reports it.
    Progress {
        /// Percent 0 to 100.
        pct: Option<f32>,
        /// What is happening.
        text: String,
    },
    /// One log line.
    Log(String),
    /// The helper refused.
    Blocked(Block),
    /// The helper finished.
    Done {
        /// It worked.
        ok: bool,
        /// Summary or failure text.
        text: String,
        /// Result of an Analyze run.
        analysis: Option<Analysis>,
        /// Fingerprint of the layout after the operation.
        fingerprint_after: Option<String>,
    },
    /// The pipe broke or the helper exited without `Done`.
    Lost(String),
}
