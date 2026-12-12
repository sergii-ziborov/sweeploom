use std::path::PathBuf;
use std::time::{Duration, UNIX_EPOCH};

use sweeploom_core::{
    LiveSession, NetworkSnapshot, ProcessKey, ProcessSafetyClass, ProcessSnapshot, Recommendation,
    SessionActivity, SessionDiskUsage, SessionId, SessionKind, SessionNetworkUsage,
    SessionRecommendation, SessionSafety,
};

use super::super::session_lookup::ProcessIndex;
use super::{groups, members};

pub(in crate::screens) fn process(
    pid: u32,
    name: &str,
    args: &[&str],
    rss: u64,
) -> ProcessSnapshot {
    let started = Some(UNIX_EPOCH + Duration::from_secs(1_700_000_000 + u64::from(pid)));
    ProcessSnapshot {
        key: ProcessKey::new(pid, started),
        pid,
        parent: None,
        name: name.to_owned(),
        exe: Some(PathBuf::from("apps").join(name)),
        cwd: None,
        command: args.iter().map(|arg| (*arg).to_owned()).collect(),
        started_at: started,
        runtime: Duration::from_secs(600),
        rss_bytes: rss,
        virtual_bytes: 0,
        cpu_percent: 1.0,
        accumulated_cpu_ms: 0,
        disk_read_delta: 0,
        disk_write_delta: 0,
        network: NetworkSnapshot::default(),
        project: None,
        session: None,
        safety_class: ProcessSafetyClass::Unknown,
    }
}

pub(in crate::screens) fn session(kind: SessionKind, all: &[ProcessSnapshot]) -> LiveSession {
    LiveSession {
        id: SessionId(1),
        kind,
        project: None,
        processes: all.iter().map(|item| item.key).collect(),
        started_at: None,
        observed_last_activity: None,
        rss_bytes: all.iter().map(|item| item.rss_bytes).sum(),
        cpu_percent: 0.0,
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

const MB: u64 = 1_000_000;

fn edge() -> Vec<ProcessSnapshot> {
    vec![
        process(1, "msedge.exe", &["msedge.exe"], 400 * MB),
        process(
            2,
            "msedge.exe",
            &["msedge.exe", "--type=gpu-process"],
            300 * MB,
        ),
        process(
            3,
            "msedge.exe",
            &["msedge.exe", "--type=renderer"],
            200 * MB,
        ),
        process(
            4,
            "msedge.exe",
            &["msedge.exe", "--type=renderer"],
            250 * MB,
        ),
        process(
            5,
            "msedge.exe",
            &[
                "msedge.exe",
                "--type=utility",
                "--utility-sub-type=network.mojom.NetworkService",
            ],
            50 * MB,
        ),
    ]
}

#[test]
fn members_get_their_role_from_the_command_line() {
    let all = edge();
    let session = session(SessionKind::Browser, &all);
    let index = ProcessIndex::new(&all);
    let list = members(&session, &index);
    let roles: Vec<&str> = list.iter().map(|member| member.role.as_str()).collect();
    assert_eq!(
        roles,
        [
            "Browser",
            "GPU",
            "Renderer (site unknown)",
            "Renderer (site unknown)",
            "Network service"
        ]
    );
}

#[test]
fn a_process_without_a_role_keeps_the_old_labels() {
    let all = vec![
        process(1, "node.exe", &["node.exe", "server.js"], MB),
        process(2, "helper.exe", &["helper.exe"], MB),
    ];
    let session = session(SessionKind::DevServer, &all);
    let index = ProcessIndex::new(&all);
    let list = members(&session, &index);
    assert_eq!(list[0].role, "Root");
    assert_eq!(list[1].role, "Helper");
}

#[test]
fn groups_sum_memory_by_role_and_sort_by_size() {
    let all = edge();
    let session = session(SessionKind::Browser, &all);
    let index = ProcessIndex::new(&all);
    let found = groups(&members(&session, &index));
    let names: Vec<(&str, usize, u64)> = found
        .iter()
        .map(|group| (group.label.as_str(), group.count, group.bytes))
        .collect();
    assert_eq!(
        names,
        [
            ("Renderer", 2, 450 * MB),
            ("Browser", 1, 400 * MB),
            ("GPU", 1, 300 * MB),
            ("Network service", 1, 50 * MB),
        ]
    );
}

#[test]
fn many_small_roles_fold_into_other() {
    // Twelve different roles, each its own group.
    let lines: [&[&str]; 12] = [
        &["--type=gpu-process"],
        &["--type=crashpad-handler"],
        &["--type=zygote"],
        &["--type=ppapi"],
        &["--type=extensionHost"],
        &["--type=ptyHost"],
        &["--type=fileWatcher"],
        &["--type=shared-process"],
        &["--type=renderer"],
        &["--type=renderer", "--extension-process"],
        &[
            "--type=utility",
            "--utility-sub-type=audio.mojom.AudioService",
        ],
        &[
            "--type=utility",
            "--utility-sub-type=storage.mojom.StorageService",
        ],
    ];
    let mut all = Vec::new();
    for (at, line) in lines.iter().enumerate() {
        let mut args = vec!["msedge.exe"];
        args.extend_from_slice(line);
        let rss = (at as u64 + 1) * MB;
        all.push(process(at as u32 + 1, "msedge.exe", &args, rss));
    }
    let session = session(SessionKind::Browser, &all);
    let index = ProcessIndex::new(&all);
    let found = groups(&members(&session, &index));
    assert_eq!(found.len(), 8);
    let other = found.last().expect("other");
    assert_eq!(other.label, "Other");
    assert_eq!(other.count, 5);
    let total: u64 = found.iter().map(|group| group.bytes).sum();
    assert_eq!(
        total,
        (1..=12_u64).sum::<u64>() * MB,
        "folding keeps the sum"
    );
}
