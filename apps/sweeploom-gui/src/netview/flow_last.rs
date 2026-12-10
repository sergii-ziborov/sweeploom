//! The Last active column: when a connection last showed life, and the words
//! for it. "Last active" is the last time bytes moved when the OS counts them,
//! the last change of state when it does not (a new connection, a close in
//! progress), and the sample that dropped it for a closed flow.

use std::time::{Duration, SystemTime, UNIX_EPOCH};

use super::flow_record::{BUCKET_S, FlowRecord};
use super::fmt;

/// What the moment is the moment of.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(crate) enum LastKind {
    /// Bytes moved (the OS counts them).
    Traffic,
    /// The OS counts bytes and none moved since the flow opened.
    Idle,
    /// Still listed; no byte counts, so the moment is its last change of state.
    Open,
    /// Gone from the sockets table.
    Closed,
}

/// The last sign of life of one flow.
#[derive(Clone, Copy, Debug)]
pub(crate) struct Last {
    /// When.
    pub at: SystemTime,
    /// Of what.
    pub kind: LastKind,
}

/// Last activity of `record`.
#[must_use]
pub(crate) fn of(record: &FlowRecord) -> Last {
    if record.is_closed() {
        return Last {
            at: record.last_seen,
            kind: LastKind::Closed,
        };
    }
    if record.rx_total.is_none() {
        // Without byte counts the last thing SweepLoom can see is a change of state.
        return Last {
            at: record.state_since,
            kind: LastKind::Open,
        };
    }
    let newest = record
        .ticks()
        .filter(|tick| tick.rx > 0 || tick.tx > 0)
        .map(|tick| tick.bucket)
        .max();
    match newest {
        Some(bucket) => {
            let end = UNIX_EPOCH + Duration::from_secs((u64::from(bucket) + 1) * BUCKET_S);
            Last {
                at: end.min(record.last_seen),
                kind: LastKind::Traffic,
            }
        }
        None => Last {
            at: record.first_seen,
            kind: LastKind::Idle,
        },
    }
}

/// Cell text: `now`, `4 s`, `2 m`, `1 h`, counted from the latest sample.
#[must_use]
pub(crate) fn text(last: &Last, sample: SystemTime) -> String {
    fmt::relative(fmt::since(last.at, sample))
}

/// Hover text: the absolute local time of the last activity, and when the
/// flow was first seen.
#[must_use]
pub(crate) fn tip(last: &Last, first_seen: SystemTime, preexisting: bool) -> String {
    let at = fmt::clock(last.at);
    let head = match last.kind {
        LastKind::Traffic => format!("Last traffic at {at}"),
        LastKind::Idle => "No bytes moved since it opened".to_owned(),
        LastKind::Open => format!(
            "Last change seen at {at}. This OS gives no byte counts, so SweepLoom cannot see when data last moved."
        ),
        LastKind::Closed => format!("Closed; last listed at {at}"),
    };
    let first = fmt::clock(first_seen);
    let first = if preexisting {
        format!("First seen: open before SweepLoom started watching (at or before {first})")
    } else {
        format!("First seen at {first}")
    };
    format!("{head}\n{first}")
}
