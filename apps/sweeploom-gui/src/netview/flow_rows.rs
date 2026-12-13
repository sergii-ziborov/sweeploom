//! Rows of the flows table: built once per sample, filtered and sorted.

use std::sync::Arc;
use std::time::SystemTime;

use eframe::egui;
use sweeploom_core::{NetProto, NetState, ProcessKey};

use super::ctx::NetCtx;
use super::domain;
use super::flow_filter::Needles;
use super::flow_history::{FlowKey, FlowRecord};
use super::flow_last::{self, Last};
use super::flow_tint::state_label;
use super::service_names;

/// A sortable column.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash)]
pub(crate) enum FlowCol {
    /// When the connection last showed life; newest first by default.
    Last,
    First,
    Process,
    Proto,
    Service,
    Local,
    Remote,
    Host,
    State,
    Age,
    In,
    Out,
    Rate,
}

/// Column and direction.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash)]
pub(crate) struct FlowSort {
    /// Column.
    pub col: FlowCol,
    /// Largest first.
    pub desc: bool,
}

impl Default for FlowSort {
    fn default() -> Self {
        Self {
            col: FlowCol::Last,
            desc: true,
        }
    }
}

/// One table row, with everything pre-formatted that does not change with time.
#[derive(Clone, Debug)]
pub(crate) struct FlowRow {
    pub key: FlowKey,
    pub no: u32,
    pub last: Last,
    /// Services hosted by this process, when it is svchost.
    pub hosted: Vec<String>,
    pub owner: ProcessKey,
    pub pid: u32,
    pub process: String,
    pub proto: NetProto,
    pub service: String,
    pub local: String,
    pub remote: String,
    pub host: String,
    pub state: NetState,
    pub state_since: SystemTime,
    pub closed: bool,
    pub loopback: bool,
    pub preexisting: bool,
    pub first_seen: SystemTime,
    pub closed_at: Option<SystemTime>,
    pub rx: Option<u64>,
    pub tx: Option<u64>,
    pub rate: Option<f64>,
    pub local_port: u16,
    pub remote_port: Option<u16>,
}

/// Counts over the scope, ignoring the text filter.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub(crate) struct Summary {
    /// Connected and not closed.
    pub open: usize,
    /// Listening or bound without a remote.
    pub listening: usize,
    /// Closed and still kept.
    pub closed: usize,
}

/// What the user asked to see.
#[derive(Clone, Debug, PartialEq, Eq, Hash)]
pub(crate) struct Query {
    /// Filter text.
    pub filter: String,
    /// Include loopback.
    pub loopback: bool,
    /// Include closed flows.
    pub closed: bool,
    /// Include sockets with no remote peer (listening and bound endpoints).
    pub listeners: bool,
    /// Order.
    pub sort: FlowSort,
}

/// Rows and counts of one sample.
#[derive(Debug)]
pub(crate) struct RowSet {
    /// Visible rows in display order.
    pub rows: Vec<FlowRow>,
    /// Counts.
    pub summary: Summary,
    /// Listening sockets the toggle hides that the filter text matches. Only
    /// counted when no row is left, for the empty-state hint.
    pub hidden_listeners: usize,
}

impl RowSet {
    /// Position of a flow.
    pub(crate) fn position(&self, key: &FlowKey) -> Option<usize> {
        self.rows.iter().position(|row| row.key == *key)
    }
}

#[derive(Clone)]
struct Cached {
    epoch: u32,
    scope: u64,
    query: Query,
    set: Arc<RowSet>,
}

/// Rows for `query`. Rebuilt when the epoch, scope, filter or sort changes. A
/// paused view keeps the set it already has, except while the timeline shows
/// a past moment: every moment is rebuilt.
pub(crate) fn rows_for(
    ui: &egui::Ui,
    id: egui::Id,
    ctx: &NetCtx,
    query: &Query,
    paused: bool,
) -> Arc<RowSet> {
    let paused = ctx.local_pause(paused);
    let hit = ui.data(|data| data.get_temp::<Cached>(id));
    if let Some(hit) = hit {
        let fresh =
            hit.epoch == ctx.history.epoch && hit.scope == ctx.scope_hash && hit.query == *query;
        if fresh || (paused && hit.scope == ctx.scope_hash) {
            return hit.set;
        }
    }
    let set = Arc::new(build(ctx, query));
    ui.data_mut(|data| {
        data.insert_temp(
            id,
            Cached {
                epoch: ctx.history.epoch,
                scope: ctx.scope_hash,
                query: query.clone(),
                set: Arc::clone(&set),
            },
        );
    });
    set
}

pub(crate) fn is_loopback_flow(record: &FlowRecord) -> bool {
    domain::is_loopback(&record.key.local)
        || record.key.remote.as_ref().is_some_and(domain::is_loopback)
}

/// Build the rows of `query` over the records in scope.
pub(crate) fn build(ctx: &NetCtx, query: &Query) -> RowSet {
    let needle = Needles::parse(&query.filter);
    let mut summary = Summary::default();
    let mut rows = Vec::new();
    let mut hidden = Vec::new();
    for record in ctx.records() {
        let loopback = is_loopback_flow(record);
        if loopback && !query.loopback {
            continue;
        }
        if record.is_closed() {
            summary.closed += 1;
        } else if record.is_listener() {
            summary.listening += 1;
        } else {
            summary.open += 1;
        }
        if record.is_closed() && !query.closed {
            continue;
        }
        if record.is_listener() && !query.listeners {
            hidden.push((record, loopback));
            continue;
        }
        let row = to_row(record, loopback);
        if needle.matches(&row) {
            rows.push(row);
        }
    }
    rows.sort_by_key(|row| row.no);
    sort_rows(&mut rows, query.sort);
    let hidden_listeners = if rows.is_empty() {
        hidden
            .iter()
            .filter(|(record, loopback)| needle.matches(&to_row(record, *loopback)))
            .count()
    } else {
        0
    };
    RowSet {
        rows,
        summary,
        hidden_listeners,
    }
}

fn to_row(record: &FlowRecord, loopback: bool) -> FlowRow {
    let key = record.key;
    let port = domain::service_port(&key.local, key.remote.as_ref(), record.inbound);
    let remote = key
        .remote
        .map_or_else(|| "*".to_owned(), |addr| addr.to_string());
    let named = key
        .remote
        .is_some_and(|addr| record.host != addr.ip().to_string())
        && !record.host.is_empty();
    FlowRow {
        key,
        no: record.no,
        last: flow_last::of(record),
        hosted: service_names::hosted(&record.process, record.pid),
        owner: key.owner,
        pid: record.pid,
        process: record.process.clone(),
        proto: key.proto,
        service: domain::service(key.proto, port),
        local: key.local.to_string(),
        remote,
        host: if named {
            record.host.clone()
        } else {
            "-".to_owned()
        },
        state: record.state,
        state_since: record.state_since,
        closed: record.is_closed(),
        loopback,
        preexisting: record.preexisting,
        first_seen: record.first_seen,
        closed_at: record.closed_at,
        rx: record.rx_total,
        tx: record.tx_total,
        rate: record.last_rate.map(|(rx, tx)| rx + tx),
        local_port: key.local.port(),
        remote_port: key.remote.map(|addr| addr.port()),
    }
}

fn sort_rows(rows: &mut [FlowRow], sort: FlowSort) {
    use std::cmp::Ordering;
    let order = |a: &FlowRow, b: &FlowRow| -> Ordering {
        match sort.col {
            FlowCol::First => a.no.cmp(&b.no),
            FlowCol::Last => (a.last.at.cmp(&b.last.at))
                .then_with(|| a.first_seen.cmp(&b.first_seen))
                .then_with(|| a.no.cmp(&b.no)),
            FlowCol::Process => a.process.to_lowercase().cmp(&b.process.to_lowercase()),
            FlowCol::Proto => (a.proto == NetProto::Udp).cmp(&(b.proto == NetProto::Udp)),
            FlowCol::Service => a.service.cmp(&b.service),
            FlowCol::Local => a.local.cmp(&b.local),
            FlowCol::Remote => a.remote.cmp(&b.remote),
            FlowCol::Host => a.host.to_lowercase().cmp(&b.host.to_lowercase()),
            FlowCol::State => state_label(a.state).cmp(state_label(b.state)),
            FlowCol::Age => b.first_seen.cmp(&a.first_seen),
            FlowCol::In => a.rx.cmp(&b.rx),
            FlowCol::Out => a.tx.cmp(&b.tx),
            FlowCol::Rate => a.rate.unwrap_or(-1.0).total_cmp(&b.rate.unwrap_or(-1.0)),
        }
    };
    rows.sort_by(|a, b| {
        let found = order(a, b);
        if sort.desc { found.reverse() } else { found }
    });
}
