//! The light walk the worker runs over the frames before a moment: for each
//! frame, every process's key, name, sockets, CPU and RSS. Nothing else is
//! built, and a process's sockets are rebuilt only when they changed.

use std::collections::HashMap;
use std::time::SystemTime;

use sweeploom_core::{NetworkSnapshot, ProcessKey};

use crate::KEY_FAST;
use crate::codec::State;
use crate::codec_flow::Flow;
use crate::codec_proc::{CPU, NET, OBS_RX, OBS_TX, RSS};
use crate::convert::{net_of, time_of};
use crate::dict::Dict;
use crate::frame::FrameIn;

/// One process of a walked frame.
pub(crate) struct Seen<'a> {
    pub key: ProcessKey,
    pub name: &'a str,
    /// Flows and capability flags; the summary fields are left empty.
    pub net: &'a NetworkSnapshot,
    pub cpu: f32,
    pub rss: u64,
}

/// One walked frame. `boundary` marks a good place for a replay checkpoint.
pub(crate) struct Walked<'a> {
    pub at: SystemTime,
    pub boundary: bool,
    pub procs: &'a [Seen<'a>],
}

/// What the walk calls for each frame.
pub(crate) type Visit<'v> = dyn FnMut(&Walked<'_>) + 'v;

/// Visit one whole frame: the reference store's way. Every `KEY_FAST`th
/// frame (`n`) is a checkpoint boundary.
pub(crate) fn visit_frame(frame: &FrameIn, n: usize, visit: &mut Visit<'_>) {
    let procs: Vec<Seen<'_>> = (frame.snapshot.processes.iter())
        .map(|p| Seen {
            key: p.key,
            name: &p.name,
            net: &p.network,
            cpu: p.cpu_percent,
            rss: p.rss_bytes,
        })
        .collect();
    visit(&Walked {
        at: frame.at,
        boundary: n.is_multiple_of(KEY_FAST),
        procs: &procs,
    });
}

/// Sockets per static id, rebuilt only when a process's flows change.
#[derive(Default)]
pub(crate) struct NetCache {
    nets: HashMap<u32, (Vec<Flow>, [u64; 3], NetworkSnapshot)>,
}

impl NetCache {
    /// Visit one decoded frame of the encoded store.
    pub(crate) fn visit(
        &mut self,
        state: &State,
        boundary: bool,
        dict: &Dict,
        visit: &mut Visit<'_>,
    ) {
        for p in &state.procs {
            let flags = [p.v[NET], p.v[OBS_RX], p.v[OBS_TX]];
            let fresh = self
                .nets
                .get(&p.sid)
                .is_some_and(|(flows, seen, _)| *flows == p.flows && *seen == flags);
            if !fresh {
                let net = net_of(p, dict).unwrap_or_default();
                self.nets.insert(p.sid, (p.flows.clone(), flags, net));
            }
        }
        let empty = NetworkSnapshot::default();
        let procs: Vec<Seen<'_>> = (state.procs.iter())
            .map(|p| Seen {
                key: p.key,
                name: dict.procs.get(p.sid).map_or("", |s| &s.name),
                net: self.nets.get(&p.sid).map_or(&empty, |(_, _, net)| net),
                cpu: p.v[CPU] as f32 / 100.0,
                rss: p.v[RSS] * 1024,
            })
            .collect();
        visit(&Walked {
            at: time_of(state.head.at_ns),
            boundary,
            procs: &procs,
        });
    }
}
