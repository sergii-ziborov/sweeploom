//! The event types the bar and the tooltips read.

use std::sync::Arc;
use std::time::SystemTime;

use sweeploom_core::{ProcessKey, SessionId};

use crate::publish::Timed;
use crate::{FlowId, Level};

/// What happened.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum EventKind {
    /// A developer or browser session appeared.
    SessionStart,
    /// It went away.
    SessionEnd,
    /// A listener opened.
    ListenOpen,
    /// A listener closed.
    ListenClose,
    /// A Watch alert fired.
    Alert(Level),
    /// No samples for a while. `count` is the length in seconds.
    Gap,
    /// The timeline was cleared.
    Cleared,
    /// Processes started or exited. `count` is how many.
    Churn,
    /// The window went to the tray or came back. `count` is 1 for hidden.
    Tray,
}

/// What an event is about.
#[derive(Clone, Copy, PartialEq, Eq)]
pub enum Subject {
    /// A process.
    Process(ProcessKey),
    /// A session.
    Session(SessionId),
    /// A flow.
    Flow(FlowId),
    /// A Watch alert.
    Alert(u64),
    /// Nothing in particular.
    None,
}

/// Whether something existed at a moment.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Presence {
    /// In the frame.
    Present,
    /// Not started yet.
    NotYet {
        /// First frame that showed it.
        from: SystemTime,
    },
    /// Already gone.
    Gone {
        /// Last frame that showed it.
        at: SystemTime,
    },
    /// The timeline has no record of it.
    Unknown,
}

/// One marker on the bar.
#[derive(Clone)]
pub struct Event {
    /// Unix milliseconds.
    pub at_ms: u64,
    /// Kind.
    pub kind: EventKind,
    /// Subject.
    pub subject: Subject,
    /// Short text for the tooltip.
    pub label: Arc<str>,
    /// How many it stands for (see [`EventKind`]).
    pub count: u16,
}

impl Timed for Event {
    fn at_ms(&self) -> u64 {
        self.at_ms
    }
}
