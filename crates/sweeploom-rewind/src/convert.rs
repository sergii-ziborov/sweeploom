//! A recorded frame to numbers and ids (`intern`), and back (`expand`).
//!
//! Quantization: CPU at 0.01 %, per-core CPU at 1 %, RSS, virtual size and
//! host memory in KiB (rounded down), GPU at 0.01 %. Everything else is exact.
//! A materialized `runtime` is the frame time minus the start time.

use std::path::Path;
use std::time::{Duration, SystemTime, UNIX_EPOCH};

use sweeploom_core::{NetFlow, NetworkSnapshot, ProcessSnapshot, SessionId, SessionRecommendation};
use sweeploom_process::{CoreSplit, HostCpu, HostMemory, ProcessSnapshotSet};

use crate::codec::{Fixed, HIDDEN, Head, LIGHT, Score, State};
use crate::codec_flow::{Flow, count_in, count_out};
use crate::codec_proc::{
    ACC, CPU, DISK_R, DISK_W, Dyn, FIELDS, LEGACY, NET, OBS_RX, OBS_TX, PROJECT, Proc, RSS,
    SESSION, VIRT,
};
use crate::dict::Dict;
use crate::frame::FrameIn;
use crate::legacy::derive_legacy;
use crate::{HostAt, RecordKind, SessionScore};

const CONNECTIONS: u64 = 1;
const BYTE_RATE: u64 = 2;
const TRUNCATED: u64 = 4;
const IN_SESSION: u64 = 8;

/// Unix nanoseconds of `time`; 0 before the epoch.
pub(crate) fn ns_of(time: SystemTime) -> u64 {
    time.duration_since(UNIX_EPOCH)
        .map_or(0, |d| u64::try_from(d.as_nanos()).unwrap_or(u64::MAX))
}

/// The time of unix nanoseconds.
pub(crate) fn time_of(ns: u64) -> SystemTime {
    UNIX_EPOCH + Duration::from_nanos(ns)
}

fn kib(bytes: u64) -> u64 {
    bytes / 1024
}

fn x100(value: f32) -> u64 {
    if value.is_finite() && value > 0.0 {
        (f64::from(value) * 100.0).round() as u64
    } else {
        0
    }
}

fn head_of(frame: &FrameIn) -> Head {
    let snap = &frame.snapshot;
    let memory = &snap.memory;
    let flags = if frame.kind == RecordKind::Light {
        LIGHT
    } else {
        0
    } | if frame.hidden { HIDDEN } else { 0 };
    Head {
        at_ns: ns_of(frame.at),
        flags,
        cpu: x100(snap.cpu.usage_percent),
        mem_used: kib(memory.used_bytes),
        mem_avail: kib(memory.available_bytes),
        swap_used: kib(memory.swap_used_bytes),
        total_rss: kib(snap.total_rss_bytes),
        cores: (snap.cpu.cores.iter())
            .map(|core| core.clamp(0.0, 255.0).round() as u8)
            .collect(),
        rx: frame.host.rx_bps,
        tx: frame.host.tx_bps,
        gpu: frame.host.gpu_pct.map(x100),
        fixed: Fixed {
            mem_total: kib(memory.total_bytes),
            swap_total: kib(memory.swap_total_bytes),
            physical: snap.cpu.physical_cores.map_or(0, |n| n as u64 + 1),
            split: (snap.cpu.split).map(|s| (s.performance as u64, s.efficiency as u64)),
        },
    }
}

fn dyn_of(p: &ProcessSnapshot, dict: &mut Dict, serial: u32) -> Dyn {
    let net = &p.network;
    let mut v = [0; FIELDS];
    v[CPU] = x100(p.cpu_percent);
    v[RSS] = kib(p.rss_bytes);
    v[VIRT] = kib(p.virtual_bytes);
    v[ACC] = p.accumulated_cpu_ms;
    v[DISK_R] = p.disk_read_delta;
    v[DISK_W] = p.disk_write_delta;
    v[OBS_RX] = net.observed_rx_bytes;
    v[OBS_TX] = net.observed_tx_bytes;
    let bit = |on: bool, bit: u64| if on { bit } else { 0 };
    v[NET] = bit(net.connections_available, CONNECTIONS)
        | bit(net.byte_rate_available, BYTE_RATE)
        | bit(net.flows_truncated, TRUNCATED)
        | bit(p.session.is_some(), IN_SESSION);
    v[LEGACY] = dict.legacy_of(p.key, net, serial);
    v[PROJECT] = p
        .project
        .as_ref()
        .map_or(0, |project| u64::from(dict.projects.id(project)) + 1);
    v[SESSION] = p.session.map_or(0, |id| id.0);
    v
}

/// `frame` as numbers and dictionary ids, interning what is new. Every
/// entry it uses is marked as used by frame `serial`.
pub(crate) fn intern(frame: &FrameIn, dict: &mut Dict, serial: u32) -> State {
    let procs = (frame.snapshot.processes.iter())
        .map(|p| Proc {
            key: p.key,
            sid: dict.proc_id(p, serial),
            v: dyn_of(p, dict, serial),
            flows: (p.network.flows.iter())
                .map(|f| Flow {
                    fid: dict.flow_id(p.key, f, serial),
                    state: dict.states.id(&f.state),
                    rx: count_in(f.rx_bytes),
                    tx: count_in(f.tx_bytes),
                })
                .collect(),
        })
        .collect();
    let shapes = (frame.shapes.iter())
        .map(|shape| dict.shape_id(shape, serial))
        .collect();
    let scores = (frame.scores.iter())
        .map(|s| Score {
            class: dict
                .classes
                .id(&(s.activity, s.recommendation.recommendation)),
            est: s.recommendation.estimated_reclaimable_rss,
            last: s.last_activity.map_or(0, |t| ns_of(t).saturating_add(1)),
        })
        .collect();
    State {
        head: head_of(frame),
        procs,
        shapes,
        scores,
    }
}

fn flow_of(flow: &Flow, dict: &Dict) -> Option<NetFlow> {
    let fixed = dict.flows.get(flow.fid)?;
    Some(NetFlow {
        proto: fixed.id.proto,
        local: fixed.id.local,
        remote: fixed.id.remote,
        state: *dict.states.get(flow.state)?,
        inbound: fixed.inbound,
        host: fixed.host.to_string(),
        rx_bytes: count_out(flow.rx),
        tx_bytes: count_out(flow.tx),
        link: fixed.link.as_deref().map(str::to_owned),
    })
}

/// Flows and capability flags of `p`, without the summary fields: what the
/// flow replay reads.
pub(crate) fn net_of(p: &Proc, dict: &Dict) -> Option<NetworkSnapshot> {
    Some(NetworkSnapshot {
        connections_available: p.v[NET] & CONNECTIONS != 0,
        byte_rate_available: p.v[NET] & BYTE_RATE != 0,
        observed_rx_bytes: p.v[OBS_RX],
        observed_tx_bytes: p.v[OBS_TX],
        flows: (p.flows.iter())
            .map(|f| flow_of(f, dict))
            .collect::<Option<_>>()?,
        flows_truncated: p.v[NET] & TRUNCATED != 0,
        ..NetworkSnapshot::default()
    })
}

fn process_of(p: &Proc, at: SystemTime, dict: &Dict) -> Option<ProcessSnapshot> {
    let s = dict.procs.get(p.sid)?;
    let mut network = net_of(p, dict)?;
    match p.v[LEGACY] {
        0 => derive_legacy(&network.flows).apply(&mut network),
        id => dict
            .legacy
            .get(u32::try_from(id - 1).ok()?)?
            .apply(&mut network),
    }
    let project = match p.v[PROJECT] {
        0 => None,
        id => Some(dict.projects.get(u32::try_from(id - 1).ok()?)?.clone()),
    };
    Some(ProcessSnapshot {
        key: s.key,
        pid: s.pid,
        parent: s.parent,
        name: s.name.to_string(),
        exe: s.exe.as_deref().map(Path::to_path_buf),
        cwd: s.cwd.as_deref().map(Path::to_path_buf),
        command: s.command.to_vec(),
        started_at: s.started_at,
        runtime: (s.started_at)
            .and_then(|started| at.duration_since(started).ok())
            .unwrap_or_default(),
        rss_bytes: p.v[RSS] * 1024,
        virtual_bytes: p.v[VIRT] * 1024,
        cpu_percent: p.v[CPU] as f32 / 100.0,
        accumulated_cpu_ms: p.v[ACC],
        disk_read_delta: p.v[DISK_R],
        disk_write_delta: p.v[DISK_W],
        network,
        project,
        session: (p.v[NET] & IN_SESSION != 0).then_some(SessionId(p.v[SESSION])),
        safety_class: s.safety_class,
    })
}

/// The host part of a header.
pub(crate) fn host_of(head: &Head) -> HostAt {
    HostAt {
        rx_bps: head.rx,
        tx_bps: head.tx,
        gpu_pct: head.gpu.map(|gpu| gpu as f32 / 100.0),
    }
}

fn snapshot_of(head: &Head, processes: Vec<ProcessSnapshot>) -> ProcessSnapshotSet {
    let fixed = &head.fixed;
    ProcessSnapshotSet {
        captured_at: time_of(head.at_ns),
        processes,
        memory: HostMemory {
            total_bytes: fixed.mem_total * 1024,
            used_bytes: head.mem_used * 1024,
            available_bytes: head.mem_avail * 1024,
            swap_total_bytes: fixed.swap_total * 1024,
            swap_used_bytes: head.swap_used * 1024,
        },
        cpu: HostCpu {
            usage_percent: head.cpu as f32 / 100.0,
            cores: head.cores.iter().copied().map(f32::from).collect(),
            physical_cores: fixed.physical.checked_sub(1).map(|n| n as usize),
            split: fixed.split.map(|(p, e)| CoreSplit {
                performance: p as usize,
                efficiency: e as usize,
            }),
        },
        total_rss_bytes: head.total_rss * 1024,
    }
}

/// The recorded frame of `state`. `None` when an id is missing (a bug).
pub(crate) fn expand(state: &State, dict: &Dict) -> Option<FrameIn> {
    let at = time_of(state.head.at_ns);
    let processes = (state.procs.iter())
        .map(|p| process_of(p, at, dict))
        .collect::<Option<Vec<_>>>()?;
    let shapes = (state.shapes.iter())
        .map(|id| dict.shapes.get(*id).cloned())
        .collect::<Option<Vec<_>>>()?;
    let scores = (shapes.iter().zip(&state.scores))
        .map(|(shape, score)| {
            let &(activity, recommendation) = dict.classes.get(score.class)?;
            Some(SessionScore {
                id: shape.id,
                activity,
                recommendation: SessionRecommendation {
                    recommendation,
                    estimated_reclaimable_rss: score.est,
                },
                last_activity: score.last.checked_sub(1).map(time_of),
            })
        })
        .collect::<Option<Vec<_>>>()?;
    let head = &state.head;
    Some(FrameIn {
        at,
        kind: if head.flags & LIGHT != 0 {
            RecordKind::Light
        } else {
            RecordKind::Full
        },
        hidden: head.flags & HIDDEN != 0,
        snapshot: snapshot_of(head, processes),
        shapes,
        scores,
        host: host_of(head),
    })
}
