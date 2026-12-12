//! `SWEEPLOOM_SHOTS_FAKE=inspector`: made-up multi-process sessions (a browser,
//! an Electron app and an editor) and their window and tab titles, for the
//! Inspector shots. The processes and titles are invented; nothing is read from
//! the real machine.

use std::path::PathBuf;
use std::time::{Duration, SystemTime};

use sweeploom_core::{
    LiveSession, NetworkSnapshot, ProcessKey, ProcessSafetyClass, ProcessSnapshot, Recommendation,
    SessionActivity, SessionDiskUsage, SessionId, SessionKind, SessionNetworkUsage,
    SessionRecommendation, SessionSafety,
};

use crate::app::SweepLoomApp;

/// Fake Edge session.
pub(super) const EDGE: SessionId = SessionId(9_001);
/// Fake Claude desktop session.
pub(super) const CLAUDE: SessionId = SessionId(9_002);
/// Fake VS Code session.
pub(super) const CODE: SessionId = SessionId(9_003);

const MB: u64 = 1_000_000;
const EDGE_EXE: &str = r"C:\Program Files (x86)\Microsoft\Edge\Application\msedge.exe";
const CLAUDE_EXE: &str = r"C:\Users\demo\AppData\Local\AnthropicClaude\app-1.0.0\claude.exe";
const CODE_EXE: &str = r"C:\Users\demo\AppData\Local\Programs\Microsoft VS Code\Code.exe";

/// One planned process: pid, arguments after the executable, memory, CPU, age.
type Spec = (u32, &'static [&'static str], u64, f32, u64);

fn s(pid: u32, args: &'static [&'static str], rss: u64, cpu: f32, age: u64) -> Spec {
    (pid, args, rss, cpu, age)
}

fn build(exe: &str, now: SystemTime, root: u32, spec: Spec) -> ProcessSnapshot {
    let (pid, args, rss, cpu, age) = spec;
    let started = now - Duration::from_secs(age);
    let name = exe.rsplit('\\').next().unwrap_or(exe).to_owned();
    let mut command = vec![exe.to_owned()];
    command.extend(args.iter().map(|arg| (*arg).to_owned()));
    ProcessSnapshot {
        key: ProcessKey::new(pid, Some(started)),
        pid,
        parent: (pid != root)
            .then(|| ProcessKey::new(root, Some(now - Duration::from_secs(11_500)))),
        name,
        exe: Some(PathBuf::from(exe)),
        cwd: None,
        command,
        started_at: Some(started),
        runtime: Duration::from_secs(age),
        rss_bytes: rss * MB,
        virtual_bytes: 0,
        cpu_percent: cpu,
        accumulated_cpu_ms: 0,
        disk_read_delta: 0,
        disk_write_delta: 0,
        network: NetworkSnapshot::default(),
        project: None,
        session: None,
        safety_class: ProcessSafetyClass::Unknown,
    }
}

const NET: &str = "--utility-sub-type=network.mojom.NetworkService";
const STORAGE: &str = "--utility-sub-type=storage.mojom.StorageService";
const AUDIO: &str = "--utility-sub-type=audio.mojom.AudioService";
const VIDEO: &str = "--utility-sub-type=video_capture.mojom.VideoCaptureService";
const DECODER: &str = "--utility-sub-type=data_decoder.mojom.DataDecoderService";
const NODE: &str = "--utility-sub-type=node.mojom.NodeService";

fn edge_specs() -> Vec<Spec> {
    vec![
        s(14_984, &[], 468, 1.4, 11_500),
        s(15_020, &["--type=gpu-process"], 312, 3.8, 11_490),
        s(15_044, &["--type=utility", NET], 96, 0.6, 11_490),
        s(15_052, &["--type=utility", STORAGE], 41, 0.0, 11_489),
        s(15_060, &["--type=utility", AUDIO], 29, 0.2, 11_480),
        s(15_061, &["--type=utility", VIDEO], 24, 0.0, 9_000),
        s(15_070, &["--type=utility", DECODER], 21, 0.0, 8_900),
        s(15_080, &["--type=crashpad-handler"], 6, 0.0, 11_500),
        s(
            15_101,
            &["--type=renderer", "--extension-process"],
            64,
            0.0,
            11_400,
        ),
        s(
            15_102,
            &["--type=renderer", "--extension-process"],
            58,
            0.0,
            11_400,
        ),
        s(
            15_103,
            &["--type=renderer", "--extension-process"],
            52,
            0.0,
            11_400,
        ),
        s(15_210, &["--type=renderer"], 424, 6.2, 10_800),
        s(15_211, &["--type=renderer"], 388, 2.1, 10_700),
        s(15_212, &["--type=renderer"], 301, 0.4, 9_300),
        s(15_213, &["--type=renderer"], 266, 0.0, 8_200),
        s(15_214, &["--type=renderer"], 212, 0.0, 7_100),
        s(15_215, &["--type=renderer"], 187, 0.1, 6_000),
        s(15_216, &["--type=renderer"], 154, 0.0, 4_900),
        s(15_217, &["--type=renderer"], 131, 0.0, 3_000),
        s(15_218, &["--type=renderer"], 118, 0.0, 1_800),
        s(15_219, &["--type=renderer"], 96, 0.0, 900),
        s(15_220, &["--type=renderer"], 88, 0.0, 400),
        s(15_221, &["--type=renderer"], 74, 0.0, 120),
    ]
}

fn claude_specs() -> Vec<Spec> {
    vec![
        s(21_496, &[], 224, 0.9, 7_200),
        s(21_520, &["--type=gpu-process"], 181, 1.2, 7_190),
        s(21_544, &["--type=utility", NET], 62, 0.3, 7_190),
        s(21_552, &["--type=utility", STORAGE], 31, 0.0, 7_189),
        s(21_560, &["--type=utility", NODE], 74, 0.5, 7_180),
        s(
            21_610,
            &["--type=renderer", "--app-path=C:\\app\\resources\\app.asar"],
            158,
            1.0,
            7_170,
        ),
        s(
            21_611,
            &["--type=renderer", "--app-path=C:\\app\\resources\\app.asar"],
            119,
            0.2,
            7_100,
        ),
        s(
            21_612,
            &["--type=renderer", "--app-path=C:\\app\\resources\\app.asar"],
            93,
            0.0,
            6_000,
        ),
    ]
}

fn code_specs() -> Vec<Spec> {
    vec![
        s(30_112, &[], 262, 0.7, 14_000),
        s(30_130, &["--type=gpu-process"], 203, 2.4, 13_990),
        s(30_144, &["--type=utility", NET], 52, 0.1, 13_990),
        s(
            30_150,
            &["--type=renderer", "--vscode-window-config=vscode:demo"],
            524,
            4.1,
            13_980,
        ),
        s(
            30_160,
            &["bootstrap-fork", "--type=extensionHost"],
            386,
            3.3,
            13_970,
        ),
        s(
            30_161,
            &["bootstrap-fork", "--type=ptyHost"],
            63,
            0.0,
            13_970,
        ),
        s(
            30_162,
            &["bootstrap-fork", "--type=fileWatcher"],
            71,
            0.2,
            13_970,
        ),
        s(
            30_170,
            &["jsonServerMain", "--node-ipc", "--clientProcessId=30160"],
            94,
            0.0,
            13_900,
        ),
        s(
            30_171,
            &["tsserver.js", "--useInferredProjectPerProjectRoot"],
            188,
            1.8,
            13_900,
        ),
        s(30_172, &["--type=utility", NODE], 120, 0.0, 13_900),
    ]
}

fn session(id: SessionId, kind: SessionKind, list: &[ProcessSnapshot]) -> LiveSession {
    LiveSession {
        id,
        kind,
        project: None,
        processes: list.iter().map(|item| item.key).collect(),
        started_at: list.first().and_then(|item| item.started_at),
        observed_last_activity: None,
        rss_bytes: list.iter().map(|item| item.rss_bytes).sum(),
        cpu_percent: list.iter().map(|item| item.cpu_percent).sum(),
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

/// Put the three fake sessions into the live sample. Cheap and idempotent: it
/// runs every frame because each real sample replaces the lists.
pub(super) fn overlay(app: &mut SweepLoomApp) {
    let Some(snapshot) = app.snapshot.as_mut() else {
        return;
    };
    if app.sessions.iter().any(|item| item.id == EDGE) {
        return;
    }
    let now = snapshot.captured_at;
    for (id, kind, exe, specs) in [
        (EDGE, SessionKind::Browser, EDGE_EXE, edge_specs()),
        (CLAUDE, SessionKind::ClaudeCode, CLAUDE_EXE, claude_specs()),
        (CODE, SessionKind::GenericApp, CODE_EXE, code_specs()),
    ] {
        let root = specs[0].0;
        let list: Vec<ProcessSnapshot> = specs
            .into_iter()
            .map(|spec| build(exe, now, root, spec))
            .collect();
        app.sessions.push(session(id, kind, &list));
        snapshot.processes.extend(list);
    }
}
