//! Processes, sessions and listings for tests.

use std::path::PathBuf;
use std::time::{Duration, UNIX_EPOCH};

use sweeploom_core::{
    LiveSession, NetworkSnapshot, ProcessKey, ProcessSafetyClass, ProcessSnapshot, Recommendation,
    SessionActivity, SessionDiskUsage, SessionId, SessionKind, SessionNetworkUsage,
    SessionRecommendation, SessionSafety,
};
use sweeploom_procio::{Listing, OpenFile, OpenKind};

/// A running process with a stable key.
pub(in crate::inspect) fn process(pid: u32, name: &str) -> ProcessSnapshot {
    ProcessSnapshot {
        key: ProcessKey::new(pid, Some(UNIX_EPOCH + Duration::from_secs(1_700_000_000))),
        pid,
        parent: None,
        name: name.to_owned(),
        exe: Some(PathBuf::from("tools").join(name)),
        cwd: Some(PathBuf::from("work").join("app")),
        command: vec![name.to_owned(), "--port".to_owned(), "5173".to_owned()],
        started_at: Some(UNIX_EPOCH + Duration::from_secs(1_700_000_000)),
        runtime: Duration::from_secs(8040),
        rss_bytes: 412_000_000,
        virtual_bytes: 0,
        cpu_percent: 3.2,
        accumulated_cpu_ms: 0,
        disk_read_delta: 1000,
        disk_write_delta: 0,
        network: NetworkSnapshot {
            connections_available: true,
            listening_ports: vec![5173],
            ..NetworkSnapshot::default()
        },
        project: None,
        session: None,
        safety_class: ProcessSafetyClass::DevServer,
    }
}

/// A session over `members`.
pub(in crate::inspect) fn session(id: u64, members: &[&ProcessSnapshot]) -> LiveSession {
    LiveSession {
        id: SessionId(id),
        kind: SessionKind::DevServer,
        project: None,
        processes: members.iter().map(|process| process.key).collect(),
        started_at: None,
        observed_last_activity: None,
        rss_bytes: members.iter().map(|process| process.rss_bytes).sum(),
        cpu_percent: 3.2,
        disk: SessionDiskUsage::default(),
        network: SessionNetworkUsage::default(),
        activity: SessionActivity::Active,
        safety: SessionSafety::user(),
        recommendation: SessionRecommendation {
            recommendation: Recommendation::Keep,
            estimated_reclaimable_rss: 0,
        },
    }
}

fn file(path: &str, read: bool, write: bool) -> OpenFile {
    OpenFile {
        path: PathBuf::from(path),
        kind: OpenKind::File,
        read,
        write,
    }
}

/// A listing with files in two folders, one open for writing, and a held folder.
pub(in crate::inspect) fn listing() -> Listing {
    let mut items = vec![
        file(
            "work/app/target/debug/.fingerprint/a/lib-a.json",
            false,
            true,
        ),
        file("work/app/target/debug/.fingerprint/a/dep-a", true, false),
        file("work/app/target/debug/deps/liba.rlib", true, false),
        file("work/app/src/main.rs", true, true),
    ];
    items.push(OpenFile {
        path: PathBuf::from("work/app"),
        kind: OpenKind::Dir,
        read: false,
        write: false,
    });
    Listing::Files {
        items,
        truncated: false,
        timed_out: false,
        skipped: 0,
    }
}
