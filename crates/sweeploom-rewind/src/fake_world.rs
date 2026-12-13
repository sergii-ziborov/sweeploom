//! The made-up machine behind `FakeTimeline`: processes, flows and the story.

use std::net::{IpAddr, Ipv4Addr, SocketAddr};
use std::time::{Duration, SystemTime};

use sweeploom_core::{
    NetFlow, NetPeer, NetProto, NetState, NetworkSnapshot, ProcessKey, ProcessSafetyClass,
    ProcessSnapshot,
};
use sweeploom_process::{HostCpu, HostMemory, ProcessSnapshotSet};

use crate::FakeShape;
use crate::fake_story::{Role, noise};

const NAMES: [&str; 8] = [
    "chrome.exe",
    "svchost.exe",
    "Code.exe",
    "explorer.exe",
    "slack.exe",
    "msedge.exe",
    "Teams.exe",
    "OneDrive.exe",
];
const LISTEN_PORTS: [u16; 12] = [
    135, 445, 5040, 49664, 49665, 49666, 49667, 3389, 8080, 9229, 5353, 7680,
];

fn key_at(now: SystemTime, pid: u32, from: i64) -> ProcessKey {
    let started = now.checked_sub(Duration::from_secs(from.unsigned_abs()));
    ProcessKey::new(pid, started)
}

fn addr(a: u8, b: u8, port: u16) -> SocketAddr {
    SocketAddr::new(IpAddr::V4(Ipv4Addr::new(a, b, 0, 1)), port)
}

fn open(local: SocketAddr, remote: SocketAddr, host: &str, rate: u64, age: u64) -> NetFlow {
    NetFlow {
        proto: NetProto::Tcp,
        local,
        remote: Some(remote),
        state: NetState::Established,
        inbound: false,
        host: host.to_owned(),
        rx_bytes: Some(rate * age * 3),
        tx_bytes: Some(rate * age),
        link: None,
    }
}

fn listener(port: u16) -> NetFlow {
    NetFlow {
        proto: NetProto::Tcp,
        local: addr(0, 0, port),
        remote: None,
        state: NetState::Listen,
        inbound: false,
        host: String::new(),
        rx_bytes: None,
        tx_bytes: None,
        link: None,
    }
}

fn network(flows: Vec<NetFlow>) -> NetworkSnapshot {
    let peers: Vec<NetPeer> = flows
        .iter()
        .filter_map(|f| {
            let remote = f.remote?;
            Some(NetPeer {
                inbound: false,
                host: f.host.clone(),
                address: remote.ip().to_string(),
                port: remote.port(),
                local_port: f.local.port(),
                remote_port: remote.port(),
                link: None,
            })
        })
        .collect();
    NetworkSnapshot {
        connections_available: true,
        byte_rate_available: true,
        observed_rx_bytes: flows.iter().filter_map(|f| f.rx_bytes).sum(),
        observed_tx_bytes: flows.iter().filter_map(|f| f.tx_bytes).sum(),
        listening_ports: flows
            .iter()
            .filter(|f| f.remote.is_none())
            .map(|f| f.local.port())
            .collect(),
        remotes: peers
            .iter()
            .map(|p| format!("{}:{}", p.host, p.port))
            .collect(),
        peers,
        links: Vec::new(),
        flows,
        flows_truncated: false,
    }
}

/// What `process` needs besides the key.
struct Look<'a> {
    parent: Option<ProcessKey>,
    name: &'a str,
    command: Vec<String>,
    cwd: &'a str,
    class: ProcessSafetyClass,
    cpu: f32,
    rss_mb: u64,
}

fn process(
    key: ProcessKey,
    look: Look<'_>,
    at: SystemTime,
    flows: Vec<NetFlow>,
) -> ProcessSnapshot {
    let started = key.started_at();
    ProcessSnapshot {
        key,
        pid: key.pid,
        parent: look.parent,
        exe: Some(format!("C:\\Program Files\\{}", look.name).into()),
        name: look.name.to_owned(),
        cwd: Some(look.cwd.into()),
        command: look.command,
        started_at: started,
        runtime: started
            .and_then(|s| at.duration_since(s).ok())
            .unwrap_or_default(),
        rss_bytes: look.rss_mb << 20,
        virtual_bytes: look.rss_mb << 21,
        cpu_percent: look.cpu,
        accumulated_cpu_ms: 1000 + (look.cpu * 10.0) as u64,
        disk_read_delta: u64::from(look.cpu > 20.0) * 4096,
        disk_write_delta: u64::from(look.cpu > 20.0) * 8192,
        network: network(flows),
        project: None,
        session: None,
        safety_class: look.class,
    }
}

fn background(
    now: SystemTime,
    at: SystemTime,
    off: i64,
    shape: &FakeShape,
) -> Vec<ProcessSnapshot> {
    let t = off.unsigned_abs();
    let listeners = shape.flows / 5;
    (0..shape.procs)
        .map(|i| {
            let name = NAMES[i % NAMES.len()];
            let spiky = noise(i as u64, t / 7) > 0.96;
            let cpu = if spiky {
                15.0 + noise(i as u64, t) * 20.0
            } else {
                noise(i as u64, t) * 2.5
            };
            let mut flows = Vec::new();
            if i < listeners {
                flows.push(listener(LISTEN_PORTS[i % LISTEN_PORTS.len()]));
            }
            if i < shape.flows - listeners {
                let local = addr(192, 168, 50_000 + i as u16);
                flows.push(open(
                    local,
                    addr(20 + (i % 40) as u8, (i % 250) as u8, 443),
                    "edge.example.net",
                    3_000,
                    u64::try_from(off.saturating_add(700)).unwrap_or(0),
                ));
            }
            let look = Look {
                parent: None,
                name,
                command: vec![name.to_owned()],
                cwd: "C:\\Users\\dev",
                class: ProcessSafetyClass::UserApp,
                cpu,
                rss_mb: 40 + (i as u64 * 7919 % 360),
            };
            process(
                key_at(now, 2000 + 4 * i as u32, -86_400 - i as i64 * 60),
                look,
                at,
                flows,
            )
        })
        .collect()
}

fn story_flows(role: &Role, off: i64) -> Vec<NetFlow> {
    match role.pid {
        9200 => vec![listener(5173)],
        9300 if off >= -220 => (0..12_u8)
            .map(|n| {
                let local = addr(192, 168, 52_000 + u16::from(n));
                open(
                    local,
                    addr(104, 16 + n, 443),
                    "registry.npmjs.org",
                    40_000,
                    (off + 220) as u64,
                )
            })
            .collect(),
        _ => Vec::new(),
    }
}

pub(crate) fn snapshot_at(
    now: SystemTime,
    off: i64,
    shape: &FakeShape,
    story: &[Role],
) -> ProcessSnapshotSet {
    let at = if off >= 0 {
        now + Duration::from_secs(off.unsigned_abs())
    } else {
        now - Duration::from_secs(off.unsigned_abs())
    };
    let t = off.unsigned_abs();
    let mut processes = background(now, at, off, shape);
    for item in story.iter().filter(|r| (r.from..r.to).contains(&off)) {
        let parent = item
            .parent
            .and_then(|pid| story.iter().find(|r| r.pid == pid))
            .map(|r| key_at(now, r.pid, r.from));
        let command = if item.command.is_empty() {
            vec![item.name]
        } else {
            item.command.to_vec()
        };
        let look = Look {
            parent,
            name: item.name,
            command: command.into_iter().map(str::to_owned).collect(),
            cwd: item.cwd,
            class: item.class,
            cpu: item.cpu
                + if item.cpu > 50.0 {
                    0.0
                } else {
                    noise(u64::from(item.pid), t)
                },
            rss_mb: item.rss_mb,
        };
        processes.push(process(
            key_at(now, item.pid, item.from),
            look,
            at,
            story_flows(item, off),
        ));
    }
    host_of(at, off, processes)
}

fn host_of(at: SystemTime, off: i64, processes: Vec<ProcessSnapshot>) -> ProcessSnapshotSet {
    let t = off.unsigned_abs();
    let burst = (-450..-400).contains(&off);
    let usage = if burst { 85.0 } else { 8.0 + noise(t, 1) * 7.0 };
    let total: u64 = 32 << 30;
    let used = (12 << 30) + if burst { 4 << 30 } else { 0 } + (noise(t, 2) * 5e7) as u64;
    let rss = processes.iter().map(|p| p.rss_bytes).sum();
    ProcessSnapshotSet {
        captured_at: at,
        processes,
        memory: HostMemory {
            total_bytes: total,
            used_bytes: used,
            available_bytes: total - used,
            swap_total_bytes: 4 << 30,
            swap_used_bytes: 1 << 29,
        },
        cpu: HostCpu {
            usage_percent: usage,
            cores: (0..16_u64)
                .map(|c| (usage + (noise(t, 10 + c) - 0.5) * 10.0).clamp(0.0, 100.0))
                .collect(),
            physical_cores: Some(8),
            split: None,
        },
        total_rss_bytes: rss,
    }
}
