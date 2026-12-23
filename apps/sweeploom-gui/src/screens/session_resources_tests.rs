use std::time::{Duration, UNIX_EPOCH};

use sweeploom_core::{
    LiveSession, NetFlow, NetProto, NetState, NetworkSnapshot, ProcessKey, ProcessSnapshot,
    Recommendation, SessionActivity, SessionDiskUsage, SessionId, SessionKind, SessionNetworkUsage,
    SessionRecommendation, SessionSafety,
};
use sweeploom_hostperf::{GpuNow, GpuProc};
use sweeploom_process::{HostCpu, HostMemory, ProcessSnapshotSet};

use super::{disk_rate, gpu_rate, network_rate, sum_rate};
use crate::netview::FlowHistory;

fn key(pid: u32) -> ProcessKey {
    ProcessKey::new(pid, Some(UNIX_EPOCH))
}

fn session(keys: Vec<ProcessKey>) -> LiveSession {
    LiveSession {
        id: SessionId(1),
        kind: SessionKind::DevServer,
        project: None,
        processes: keys,
        started_at: None,
        observed_last_activity: None,
        rss_bytes: 0,
        cpu_percent: 0.0,
        disk: SessionDiskUsage {
            read_bytes: 2_000_000,
            write_bytes: 1_000_000,
        },
        network: SessionNetworkUsage {
            connections_available: true,
            byte_rate_available: true,
            ..SessionNetworkUsage::default()
        },
        activity: SessionActivity::Active,
        safety: SessionSafety::user(),
        recommendation: SessionRecommendation {
            recommendation: Recommendation::Keep,
            estimated_reclaimable_rss: 0,
        },
    }
}

fn process(key: ProcessKey, at_rx: u64, at_tx: u64, bytes: bool) -> ProcessSnapshot {
    ProcessSnapshot {
        key,
        pid: key.pid,
        parent: None,
        name: "node".into(),
        exe: None,
        cwd: None,
        command: Vec::new(),
        started_at: Some(UNIX_EPOCH),
        runtime: Duration::ZERO,
        rss_bytes: 0,
        virtual_bytes: 0,
        cpu_percent: 0.0,
        accumulated_cpu_ms: 0,
        disk_read_delta: 0,
        disk_write_delta: 0,
        network: NetworkSnapshot {
            connections_available: true,
            byte_rate_available: bytes,
            flows: vec![NetFlow {
                proto: NetProto::Tcp,
                local: "127.0.0.1:10000".parse().unwrap(),
                remote: Some("127.0.0.1:443".parse().unwrap()),
                state: NetState::Established,
                inbound: false,
                host: "localhost".into(),
                rx_bytes: bytes.then_some(at_rx),
                tx_bytes: bytes.then_some(at_tx),
                link: None,
            }],
            ..NetworkSnapshot::default()
        },
        project: None,
        session: None,
        safety_class: sweeploom_core::ProcessSafetyClass::DeveloperTool,
    }
}

fn snapshot(at: u64, rx: u64, tx: u64, bytes: bool) -> ProcessSnapshotSet {
    ProcessSnapshotSet {
        captured_at: UNIX_EPOCH + Duration::from_secs(at),
        processes: vec![process(key(7), rx, tx, bytes)],
        memory: HostMemory::default(),
        cpu: HostCpu::default(),
        total_rss_bytes: 0,
    }
}

#[test]
fn disk_delta_becomes_a_rate_only_with_a_real_elapsed_interval() {
    let session = session(vec![key(7)]);
    assert_eq!(
        disk_rate(&session, Some(Duration::from_secs(2))),
        Some((1_000_000.0, 500_000.0))
    );
    assert_eq!(disk_rate(&session, Some(Duration::ZERO)), None);
    assert_eq!(disk_rate(&session, None), None);
}

#[test]
fn network_rates_sum_only_open_flows_owned_by_the_session() {
    let mut history = FlowHistory::default();
    history.ingest(&snapshot(100, 0, 0, true));
    history.ingest(&snapshot(102, 200, 100, true));
    assert_eq!(
        network_rate(&session(vec![key(7)]), &history),
        Some((100.0, 50.0))
    );
    assert_eq!(
        network_rate(&session(vec![key(8)]), &history),
        Some((0.0, 0.0))
    );
}

#[test]
fn network_without_per_flow_byte_rates_is_unavailable_not_zero() {
    let mut history = FlowHistory::default();
    history.ingest(&snapshot(100, 0, 0, false));
    history.ingest(&snapshot(102, 0, 0, false));
    assert_eq!(network_rate(&session(vec![key(7)]), &history), None);
}

#[test]
fn gpu_sums_matching_processes_and_distinguishes_missing_counters() {
    let gpu = GpuNow {
        per_pid: vec![
            GpuProc {
                pid: 7,
                total_pct: 37.5,
                ..GpuProc::default()
            },
            GpuProc {
                pid: 8,
                total_pct: 90.0,
                ..GpuProc::default()
            },
        ],
        ..GpuNow::default()
    };
    assert_eq!(gpu_rate(&session(vec![key(7)]), Some(&gpu)), Some(37.5));
    assert_eq!(gpu_rate(&session(vec![key(7)]), None), None);
}

#[test]
fn grouped_rates_require_every_member_to_be_known() {
    assert_eq!(
        sum_rate(&[Some((10.0, 2.0)), Some((20.0, 3.0))]),
        Some((30.0, 5.0))
    );
    assert_eq!(sum_rate(&[Some((10.0, 2.0)), None]), None);
}
