//! Decision sites read live state, whatever the screens show.

use sweeploom_core::ProcessKey;

use super::seam_tests::{fake_app, frame_of};
use super::*;

/// The process that runs now but not in the shown moment.
const UVICORN: u32 = 9600;

fn key_of(snapshot: &ProcessSnapshotSet, pid: u32) -> ProcessKey {
    snapshot
        .processes
        .iter()
        .find(|p| p.pid == pid)
        .expect("process")
        .key
}

#[test]
fn live_reads_the_stash_while_rewound_and_the_fields_otherwise() {
    let (mut app, fake) = fake_app();
    let now = key_of(app.snapshot.as_ref().expect("live"), UVICORN);
    assert!(live_process(&app, now).is_some() && live_processes(&app).is_some());
    seek(&mut app, fake.ago(200));
    frame_of(&mut app);
    // The screens show the past, and P is not in it ...
    assert!(
        app.snapshot
            .as_ref()
            .expect("shown")
            .processes
            .iter()
            .all(|p| p.pid != UVICORN)
    );
    // ... but every decision still sees P as running.
    assert!(live_process(&app, now).is_some());
    let processes = live_processes(&app).expect("live processes");
    assert!(processes.iter().any(|p| p.pid == UVICORN));
    assert!(
        live(&app)
            .snapshot
            .is_some_and(|s| s.captured_at == fake.now)
    );
    // Inside with_live the fields are live and the answer is the same.
    let inside = app.with_live(|app| live_processes(app).map(|p| p.len()));
    assert_eq!(inside, Some(processes.len()));
    // A reused pid never matches: the key carries the start time.
    let reused = ProcessKey::new(now.pid, Some(std::time::UNIX_EPOCH));
    assert!(live_process(&app, reused).is_none());
}

#[test]
fn live_sessions_are_found_by_id_in_the_live_state() {
    let (mut app, fake) = fake_app();
    let claude = app
        .sessions
        .iter()
        .find(|s| s.processes.iter().any(|k| k.pid == 9500))
        .expect("claude")
        .id;
    seek(&mut app, fake.ago(200));
    frame_of(&mut app);
    assert!(live_session(&app, claude).is_some());
    let vite = {
        let shown = app.sessions.iter();
        shown
            .filter(|s| s.processes.iter().any(|k| k.pid == 9200))
            .map(|s| s.id)
            .next()
    };
    let vite = vite.expect("vite session at -3:20");
    assert!(live_session(&app, vite).is_none(), "vite is gone now");
}

#[test]
fn node_versions_poll_starts_nothing_while_rewound() {
    let (mut app, fake) = fake_app();
    let mut node = app.snapshot.as_ref().expect("live").processes[0].clone();
    node.name = "node".into();
    node.exe = Some(
        std::env::temp_dir()
            .join("sweeploom-no-such-dir")
            .join("node.exe"),
    );
    let processes = [node];
    let ctx = eframe::egui::Context::default();
    seek(&mut app, fake.ago(200));
    assert!(app.node_versions.hold, "pausing holds the queries");
    app.node_versions.poll(&processes, fake.now, &ctx);
    assert!(
        !app.node_versions.started(),
        "nothing was queried for a past moment"
    );
    resume(&mut app);
    assert!(!app.node_versions.hold);
    app.node_versions.poll(&processes, fake.now, &ctx);
    assert!(
        app.node_versions.started(),
        "live samples are queried as before"
    );
}
