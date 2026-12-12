//! Data for the layout tests: a busy machine with many processes and sessions.

use std::path::PathBuf;
use std::time::{Duration, SystemTime, UNIX_EPOCH};

use sweeploom_core::{
    ActivityEvidence, Candidate, CandidateId, CandidateKind, CandidateOwner, DeletionStrategy,
    RebuildAssessment, RebuildCost, SafetyAssessment, UserPolicy,
};
use sweeploom_core::{
    LiveSession, NetworkSnapshot, ProcessKey, ProcessSafetyClass, ProcessSnapshot, Recommendation,
    SessionActivity, SessionDiskUsage, SessionId, SessionKind, SessionNetworkUsage,
    SessionRecommendation, SessionSafety,
};
use sweeploom_process::CoreSplit;

use crate::app::SweepLoomApp;

const NAMES: [&str; 8] = [
    "node", "cargo", "rustc", "chrome", "code", "python", "claude", "docker",
];
const KINDS: [SessionKind; 8] = [
    SessionKind::DevServer,
    SessionKind::Build,
    SessionKind::ClaudeCode,
    SessionKind::Browser,
    SessionKind::Mcp,
    SessionKind::GenericApp,
    SessionKind::TestRunner,
    SessionKind::Codex,
];

fn process(pid: u32) -> ProcessSnapshot {
    let name = NAMES[pid as usize % NAMES.len()];
    let started = UNIX_EPOCH + Duration::from_secs(1_700_000_000 + u64::from(pid));
    ProcessSnapshot {
        key: ProcessKey::new(pid, Some(started)),
        pid,
        parent: None,
        name: format!("{name}.exe"),
        exe: Some(PathBuf::from("tools").join(name)),
        cwd: Some(PathBuf::from("work").join(format!("app{}", pid % 9))),
        command: vec![name.to_owned(), "--port".to_owned(), "5173".to_owned()],
        started_at: Some(started),
        runtime: Duration::from_secs(8040),
        rss_bytes: 30_000_000 + u64::from(pid) * 9_000_000 % 700_000_000,
        virtual_bytes: 0,
        cpu_percent: (pid % 17) as f32,
        accumulated_cpu_ms: 0,
        disk_read_delta: 1000,
        disk_write_delta: 0,
        network: NetworkSnapshot {
            connections_available: true,
            listening_ports: vec![3000 + (pid % 40) as u16],
            ..NetworkSnapshot::default()
        },
        project: None,
        session: None,
        safety_class: ProcessSafetyClass::DevServer,
    }
}

fn session(id: u64, members: &[ProcessSnapshot]) -> LiveSession {
    let kind = KINDS[id as usize % KINDS.len()];
    let idle = id.is_multiple_of(3);
    LiveSession {
        id: SessionId(id),
        kind,
        project: None,
        processes: members.iter().map(|process| process.key).collect(),
        started_at: None,
        observed_last_activity: None,
        rss_bytes: members.iter().map(|process| process.rss_bytes).sum(),
        cpu_percent: 3.2 + id as f32,
        disk: SessionDiskUsage::default(),
        network: SessionNetworkUsage::default(),
        activity: if idle {
            SessionActivity::Idle
        } else {
            SessionActivity::Active
        },
        safety: SessionSafety::user(),
        recommendation: SessionRecommendation {
            recommendation: if idle {
                Recommendation::Recommended
            } else {
                Recommendation::Keep
            },
            estimated_reclaimable_rss: if idle { 200_000_000 } else { 0 },
        },
    }
}

fn candidate(id: u64, bytes: u64) -> Candidate {
    Candidate {
        id: CandidateId(id),
        kind: CandidateKind::BuildArtifact,
        owner: CandidateOwner::Project(sweeploom_core::ProjectId(PathBuf::from("/p"))),
        path: PathBuf::from(format!("/work/app{id}/target")),
        logical_bytes: bytes,
        allocated_bytes: None,
        file_count: 0,
        activity: ActivityEvidence::default(),
        safety: SafetyAssessment::safe(),
        rebuild: RebuildAssessment {
            cost: RebuildCost::Low,
            observed_duration_ms: None,
        },
        deletion: DeletionStrategy::PermanentGenerated,
        evidence: Vec::new(),
        user_policy: UserPolicy::Default,
    }
}

fn review_rows() -> Vec<sweeploom_dev::ReviewRow> {
    (1..=30)
        .map(|id| sweeploom_dev::ReviewRow {
            candidate: candidate(id, id * 90_000_000),
            selected: false,
            title: format!("app{id} target"),
        })
        .collect()
}

fn ai_offers() -> Vec<sweeploom_ai::AiOffer> {
    (1..=6)
        .map(|id| sweeploom_ai::AiOffer {
            title: format!("AI tool {id}"),
            selected: false,
            capped: false,
            candidate: candidate(100 + id, 400_000_000),
            entries: (1..=6)
                .map(|n| sweeploom_ai::AiEntry {
                    relative: format!("cache/{n}"),
                    class: sweeploom_ai::AiClass::Cache,
                    selected: false,
                    candidate: candidate(200 + id * 10 + n, 30_000_000),
                })
                .collect(),
        })
        .collect()
}

/// A vault that is unlocked with a few rows of each kind.
pub(crate) fn unlock_vault(app: &mut SweepLoomApp) {
    app.vault.unlocked = true;
    app.vault.folder = "C:\\Users\\demo\\Vault".to_owned();
    app.vault.items = (1..=24).map(|n| format!("token-{n}  github")).collect();
    app.vault.pins = (1..=12)
        .map(|n| format!("pin-{n}  C:\\work  src"))
        .collect();
    app.vault.logins.views = (1..=24)
        .map(|n| sweeploom_vault::LoginView {
            name: format!("login-{n}"),
            username: format!("user{n}@example.com"),
            targets: vec!["site:github.com".to_owned()],
            sequence: None,
        })
        .collect();
}

/// An app with `cores` logical cores (12P + 4E when 16), 200 processes and 20
/// sessions, so every table has more rows than any page can show.
pub(crate) fn busy_app(cores: usize) -> SweepLoomApp {
    let mut app = crate::app::for_layout_tests();
    let processes: Vec<ProcessSnapshot> = (1..=200).map(process).collect();
    app.sessions = processes
        .chunks(10)
        .enumerate()
        .map(|(index, chunk)| session(index as u64 + 1, chunk))
        .collect();
    if let Some(snapshot) = &mut app.snapshot {
        snapshot.captured_at = SystemTime::now();
        snapshot.total_rss_bytes = processes.iter().map(|p| p.rss_bytes).sum();
        snapshot.processes = processes;
        snapshot.memory.total_bytes = 51_000_000_000;
        snapshot.memory.used_bytes = 36_800_000_000;
        snapshot.memory.available_bytes = 14_200_000_000;
        snapshot.cpu.usage_percent = 83.0;
        snapshot.cpu.cores = (0..cores).map(|i| 12.0 + (i * 37 % 85) as f32).collect();
        snapshot.cpu.physical_cores = Some(cores.div_ceil(2));
        snapshot.cpu.split = (cores == 16).then_some(CoreSplit {
            performance: 12,
            efficiency: 4,
        });
    }
    app.review = review_rows();
    app.ai_offers = Some(ai_offers());
    app.volumes = vec![(PathBuf::from("C:\\"), 483_800_000_000, 107_100_000_000)];
    let owners: Vec<_> = app
        .snapshot
        .iter()
        .flat_map(|snapshot| snapshot.processes.iter().take(3))
        .map(|process| (process.key, process.name.clone()))
        .collect();
    let dests = vec!["203.0.113.5".to_owned(), "198.51.100.9".to_owned()];
    let mut alerts = crate::watch::demo::alerts(&owners, &dests);
    alerts.extend(crate::watch::demo_agents::alerts(None));
    app.watch.inject_fake(alerts);
    app
}
