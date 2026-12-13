//! Data the process Overview needs, gathered from the app once per frame.

use sweeploom_core::{ProcessKey, ProcessSnapshot, SessionId};
use sweeploom_history::Sample;

use super::facts::{self, StopRule};
use super::io_track::IoState;
use super::scope::State;
use super::{Open, Subject};
use crate::app::SweepLoomApp;

/// A series for one small graph, oldest first.
#[derive(Clone, Debug, Default)]
pub(super) struct Trace {
    pub values: Vec<f32>,
    /// Seconds the values cover.
    pub span: f64,
    /// Rewound: where the moment shown falls along the series, `0..=1`. The part
    /// after it is dimmed, and a vertical mark is drawn.
    pub mark: Option<f32>,
    /// Said instead of the usual caption, when the series is not what the live
    /// rings would give.
    pub note: Option<&'static str>,
}

/// Open and listening sockets in scope.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub(super) struct FlowCount {
    pub ready: bool,
    pub open: usize,
    pub listening: usize,
}

/// A live session the process belongs to.
#[derive(Clone, Debug)]
pub(super) struct SessionLink {
    pub id: SessionId,
    pub title: String,
    pub count: usize,
}

/// Everything the process Overview draws. Data in, actions out.
pub(super) struct ProcessView<'a> {
    pub process: &'a ProcessSnapshot,
    pub state: State,
    pub parent: String,
    pub session: Option<SessionLink>,
    pub cpu: Trace,
    pub ram: Trace,
    pub cores: usize,
    pub used_ram: u64,
    pub flows: FlowCount,
    pub io: IoState,
    pub confirm_stop: bool,
    pub note: Option<&'a str>,
    pub stop: StopRule,
    /// A past moment is shown: Stop goes back to live first.
    pub rewound: bool,
    /// Ends multi-line copies made while rewound.
    pub copy_suffix: Option<String>,
}

/// Window of the CPU and RAM graphs.
pub(super) const TRACE_WINDOW_MS: u64 = 600_000;

/// Open and listening sockets over `processes`.
pub(super) fn flow_count<'a>(
    processes: impl IntoIterator<Item = &'a ProcessSnapshot>,
) -> FlowCount {
    let mut count = FlowCount::default();
    for process in processes {
        let net = &process.network;
        if !net.connections_available {
            continue;
        }
        count.ready = true;
        count.listening += net.listening_ports.len();
        count.open += if net.flows.is_empty() {
            net.remotes.len()
        } else {
            net.flows
                .iter()
                .filter(|flow| {
                    flow.remote.is_some() && flow.state != sweeploom_core::NetState::Closed
                })
                .count()
        };
    }
    count
}

/// CPU and RAM history for one process from the sampler's rings.
pub(super) fn traces(app: &SweepLoomApp, key: ProcessKey) -> (Trace, Trace) {
    let Some(history) = app.history.get(key) else {
        return from_tail(app, key);
    };
    let newest = history.fast.recent(0).map_or(0, |sample| sample.at_unix_ms);
    let from = newest.saturating_sub(TRACE_WINDOW_MS);
    let samples: Vec<&Sample> = history
        .fast
        .iter()
        .filter(|sample| sample.at_unix_ms >= from)
        .collect();
    let span = match (samples.first(), samples.last()) {
        (Some(first), Some(last)) => (last.at_unix_ms - first.at_unix_ms) as f64 / 1000.0,
        _ => 0.0,
    };
    let cpu = samples.iter().map(|sample| sample.cpu_percent).collect();
    let ram = samples
        .iter()
        .map(|sample| sample.rss_bytes as f32)
        .collect();
    let mark = mark_at(app, &samples);
    (
        Trace {
            values: cpu,
            span,
            mark,
            note: None,
        },
        Trace {
            values: ram,
            span,
            mark,
            note: None,
        },
    )
}

/// Rewound: where the moment shown falls along `samples`, as a fraction of the
/// way across. Before the first sample it pins to the left edge.
fn mark_at(app: &SweepLoomApp, samples: &[&Sample]) -> Option<f32> {
    let at = crate::rewind::shown_at(app).map(sweeploom_rewind::unix_ms)?;
    let last = samples.len().checked_sub(1).filter(|last| *last > 0)?;
    let seen = samples
        .iter()
        .filter(|sample| sample.at_unix_ms <= at)
        .count();
    Some(seen.saturating_sub(1) as f32 / last as f32)
}

/// A process the live rings no longer hold (it ended after the moment shown)
/// charts the timeline's tail of it: CPU only, ending at the mark.
fn from_tail(app: &SweepLoomApp, key: ProcessKey) -> (Trace, Trace) {
    let Some(tail) = crate::rewind::proc_tail(app, key) else {
        return (Trace::default(), Trace::default());
    };
    let cpu = Trace {
        values: tail.spark.clone(),
        span: 0.0,
        mark: Some(1.0),
        note: Some("up to the moment shown"),
    };
    let ram = Trace {
        note: Some("not kept for this moment"),
        ..Trace::default()
    };
    (cpu, ram)
}

/// "name · pid", or "pid N" when the parent has left.
pub(super) fn parent_label(app: &SweepLoomApp, process: &ProcessSnapshot) -> String {
    let Some(key) = process.parent else {
        return "None".to_owned();
    };
    super::scope::process_of(app, key).map_or_else(
        || format!("pid {}", key.pid),
        |parent| format!("{} · {}", parent.name, parent.pid),
    )
}

/// The live session a process belongs to, when it has company.
pub(super) fn session_link(
    app: &SweepLoomApp,
    open: &Open,
    process: &ProcessSnapshot,
) -> Option<SessionLink> {
    if matches!(open.subject, Subject::Session(_)) && open.scope == super::Scope::All {
        return None;
    }
    let id = process.session?;
    let session = super::scope::session_of(app, id)?;
    (session.processes.len() > 1).then(|| SessionLink {
        id,
        title: crate::screens::session_head(app, id)
            .map_or_else(|| session.label().to_owned(), |head| head.title),
        count: session.processes.len(),
    })
}

/// Gather the Overview inputs for the process the body is about.
pub(super) fn process_view<'a>(
    app: &'a SweepLoomApp,
    open: &'a Open,
    process: &'a ProcessSnapshot,
    state: State,
) -> ProcessView<'a> {
    let (cpu, ram) = traces(app, process.key);
    ProcessView {
        process,
        state,
        parent: parent_label(app, process),
        session: session_link(app, open, process),
        cpu,
        ram,
        cores: app
            .snapshot
            .as_ref()
            .map_or(0, |snapshot| snapshot.cpu.cores.len()),
        used_ram: app.snapshot.as_ref().map_or(0, |s| s.memory.used_bytes),
        flows: flow_count([process]),
        io: app.inspect.io.state(),
        confirm_stop: open.confirm_stop,
        note: open.note.as_deref(),
        stop: facts::stop_rule(process),
        rewound: app.rewind.is_rewound(),
        copy_suffix: crate::rewind::copy_suffix(app),
    }
}
