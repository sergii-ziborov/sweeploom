//! One flow and the buckets it fills.

use std::net::SocketAddr;
use std::time::{SystemTime, UNIX_EPOCH};

use sweeploom_core::{NetFlow, NetProto, NetState, NetworkSnapshot, ProcessKey};
use sweeploom_history::Ring;

/// Width of one timeline cell.
pub(crate) const BUCKET_S: u64 = 5;
/// Buckets per record: 320 s.
const TICK_CAP: usize = 64;
/// First port of the ephemeral range on Linux (32768); Windows and macOS start
/// higher. Unconnected UDP sockets from here up are clients, not services.
const EPHEMERAL_FROM: u16 = 32768;

/// Identity of one flow across samples.
#[derive(Clone, Copy, Debug, Hash, PartialEq, Eq)]
pub(crate) struct FlowKey {
    /// Owning process.
    pub owner: ProcessKey,
    /// Protocol.
    pub proto: NetProto,
    /// Local address.
    pub local: SocketAddr,
    /// Remote address, when connected.
    pub remote: Option<SocketAddr>,
}

/// What one flow did during one 5 s bucket.
#[derive(Clone, Copy, Debug)]
pub(crate) struct FlowTick {
    /// Unix seconds divided by [`BUCKET_S`].
    pub bucket: u32,
    /// Bytes received in the bucket.
    pub rx: u32,
    /// Bytes sent in the bucket.
    pub tx: u32,
    /// Latest state seen in the bucket.
    pub state: NetState,
}

/// One flow with its history.
#[derive(Clone, Debug)]
pub(crate) struct FlowRecord {
    /// Monotonic number from 1, never reused.
    pub no: u32,
    /// Identity.
    pub key: FlowKey,
    /// Owner pid.
    pub pid: u32,
    /// Owner name.
    pub process: String,
    /// Host name, operator or address; empty without a remote.
    pub host: String,
    /// The other side connected to a local listener.
    pub inbound: bool,
    /// Interface or control name.
    pub link: Option<String>,
    /// Latest state; `Closed` once gone.
    pub state: NetState,
    /// When the state last changed.
    pub state_since: SystemTime,
    /// Already open in the first sample SweepLoom took.
    pub preexisting: bool,
    /// First sample that showed the flow.
    pub first_seen: SystemTime,
    /// Latest sample that showed the flow.
    pub last_seen: SystemTime,
    /// First sample that no longer showed it.
    pub closed_at: Option<SystemTime>,
    /// Received bytes counted by the OS, when it counts.
    pub rx_total: Option<u64>,
    /// Sent bytes counted by the OS, when it counts.
    pub tx_total: Option<u64>,
    /// Bytes per second over the last sample gap, received and sent.
    pub last_rate: Option<(f64, f64)>,
    /// The latest sample in which bytes moved. Kept apart from the buckets,
    /// which only reach back 320 s.
    pub last_traffic: Option<SystemTime>,
    /// Finished buckets, oldest first.
    pub(super) ticks: Ring<FlowTick>,
    /// The bucket still being filled.
    pub(super) cur: FlowTick,
    pub(super) seen_epoch: u32,
}

impl FlowRecord {
    /// Every bucket, oldest first, ending with the open one.
    pub(crate) fn ticks(&self) -> impl Iterator<Item = &FlowTick> + '_ {
        self.ticks.iter().chain(std::iter::once(&self.cur))
    }

    /// True once the flow left the sockets table.
    pub(crate) fn is_closed(&self) -> bool {
        self.closed_at.is_some()
    }

    /// A socket waiting for traffic: TCP listening, or UDP bound on a port
    /// below the ephemeral range. Windows lists no remote address for any UDP
    /// socket, so a UDP socket on an ephemeral port is a client (QUIC, a DNS
    /// lookup, WebRTC) and counts as a flow.
    pub(crate) fn is_listener(&self) -> bool {
        self.key.remote.is_none()
            && (self.key.proto == NetProto::Tcp || self.key.local.port() < EPHEMERAL_FROM)
    }
}

/// One process of a sample.
pub(crate) struct Source<'a> {
    /// Process key.
    pub key: ProcessKey,
    /// Image name.
    pub name: &'a str,
    /// Its sockets.
    pub net: &'a NetworkSnapshot,
}

pub(crate) fn unix_s(time: SystemTime) -> u64 {
    time.duration_since(UNIX_EPOCH).map_or(0, |d| d.as_secs())
}

pub(crate) fn bucket_of(time: SystemTime) -> u32 {
    u32::try_from(unix_s(time) / BUCKET_S).unwrap_or(u32::MAX)
}

/// Counter growth. A counter that went backwards was reset: the delta is 0.
pub(super) fn delta(total: Option<u64>, before: Option<u64>) -> u64 {
    match (total, before) {
        (Some(total), Some(before)) if total >= before => total - before,
        _ => 0,
    }
}

pub(super) fn new_record(
    no: u32,
    key: FlowKey,
    source: &Source,
    flow: &NetFlow,
    now: SystemTime,
    first: bool,
    bucket: u32,
) -> FlowRecord {
    FlowRecord {
        no,
        key,
        pid: key.owner.pid,
        process: source.name.to_owned(),
        host: flow.host.clone(),
        inbound: flow.inbound,
        link: flow.link.clone(),
        state: flow.state,
        state_since: now,
        preexisting: first,
        first_seen: now,
        last_seen: now,
        closed_at: None,
        rx_total: flow.rx_bytes,
        tx_total: flow.tx_bytes,
        last_rate: None,
        last_traffic: None,
        ticks: Ring::new(TICK_CAP),
        cur: FlowTick {
            bucket,
            rx: 0,
            tx: 0,
            state: flow.state,
        },
        seen_epoch: 0,
    }
}

pub(super) fn add_to_bucket(record: &mut FlowRecord, bucket: u32, rx: u64, tx: u64) {
    let clamp = |value: u64| u32::try_from(value).unwrap_or(u32::MAX);
    if record.cur.bucket != bucket {
        record.ticks.push(record.cur);
        record.cur = FlowTick {
            bucket,
            rx: 0,
            tx: 0,
            state: record.state,
        };
    }
    record.cur.rx = record.cur.rx.saturating_add(clamp(rx));
    record.cur.tx = record.cur.tx.saturating_add(clamp(tx));
    record.cur.state = record.state;
}
