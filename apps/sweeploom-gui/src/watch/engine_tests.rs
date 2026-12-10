use std::time::Instant;

use crate::prefs::Prefs;
use crate::watch::fixtures::{Bench, Build, at, out, proc};
use crate::watch::types::Severity;
use crate::watch::{Query, Watch};

const UNKNOWN: &str = r"C:\Program Files\Unknown\unknown.exe";

fn odd_port() -> Bench {
    let mut bench = Bench::new();
    let unknown = proc(10, "unknown.exe", Some(UNKNOWN)).flows(vec![out(
        50000,
        "203.0.113.1:4444",
        "evil.example",
    )]);
    bench.sample(0, &[]);
    bench.sample(5, &[unknown]);
    bench
}

#[test]
fn watch_store_is_inert() {
    let mut watch = Watch::inert();
    let mut bench = odd_port();
    std::mem::swap(&mut bench.watch, &mut watch);
    bench.sample(
        10,
        &[proc(10, "unknown.exe", Some(UNKNOWN)).flows(vec![out(50000, "203.0.113.1:4444", "")])],
    );
    assert!(bench.watch.alerts().is_empty());
    assert!(bench.watch.mark_app("unknown.exe").is_none());
    assert!(!bench.watch.wants_live(&Prefs::default()));
    assert!(bench.watch.take_fresh().is_empty());
    assert_eq!(bench.watch.new_count(), 0);
}

#[test]
fn markers_and_briefs_follow_open_alerts() {
    let mut bench = odd_port();
    let alert = bench.alerts("net.odd_port")[0];
    let (id, key, dest, service) = (
        alert.id,
        alert.procs[0],
        alert.dest.clone(),
        alert.service.clone(),
    );
    let mark = bench.watch.mark_app("Unknown.EXE").expect("app mark");
    assert_eq!((mark.severity, mark.count), (Severity::Medium, 1));
    assert!(bench.watch.mark_process(key).is_some());
    assert!(bench.watch.mark_flow(key, None).is_some());
    let dest = dest.expect("dest group");
    assert!(bench.watch.mark_dest(&dest).is_some());
    assert!(
        bench
            .watch
            .mark_service(&service.expect("service"))
            .is_some()
    );
    let briefs = bench.watch.alerts_for(Query::Process(&[key]));
    assert_eq!(briefs.len(), 1);
    assert_eq!(briefs[0].id, id);
    assert_eq!(bench.watch.take_fresh(), vec![id]);
    assert_eq!(bench.watch.new_count(), 1);
    bench.watch.select(id);
    assert_eq!(bench.watch.new_count(), 0);
    bench.watch.dismiss(id);
    assert!(bench.watch.mark_app("unknown.exe").is_none());
    assert!(bench.watch.alerts_for(Query::Dest(&dest)).is_empty());
}

#[test]
fn a_connection_marker_needs_the_connection_to_be_about_the_alert() {
    let bench = odd_port();
    let alert = bench.alerts("net.odd_port")[0];
    let (key, dest) = (alert.procs[0], alert.dest.clone().expect("dest group"));
    let remote = |text: &str| text.parse::<std::net::SocketAddr>().ok();
    // The flagged destination, by its group or its address.
    assert!(
        bench
            .watch
            .mark_flow_to(key, remote("203.0.113.1:4444"), Some(&dest))
            .is_some()
    );
    // Another destination of the same app, a listening socket and loopback: not marked.
    assert!(
        bench
            .watch
            .mark_flow_to(key, remote("198.51.100.9:443"), Some("other.example"))
            .is_none()
    );
    assert!(bench.watch.mark_flow_to(key, None, None).is_none());
    assert!(
        bench
            .watch
            .mark_flow_to(key, remote("127.0.0.1:80"), None)
            .is_none()
    );
    assert!(
        bench
            .watch
            .flow_alert(key, remote("198.51.100.9:443"), Some("other.example"))
            .is_none()
    );
    assert!(
        bench
            .watch
            .flow_alert(key, remote("203.0.113.1:4444"), Some(&dest))
            .is_some()
    );
}

#[test]
fn a_turned_off_rule_is_not_evaluated_and_watch_off_evaluates_nothing() {
    let mut bench = Bench::new();
    bench
        .watch
        .set_rule(crate::watch::by_id("net.odd_port").expect("rule"), false);
    let unknown =
        proc(10, "unknown.exe", Some(UNKNOWN)).flows(vec![out(50000, "203.0.113.1:4444", "")]);
    bench.sample(0, std::slice::from_ref(&unknown));
    assert_eq!(bench.fired("net.odd_port"), None);
    let mut off = Bench::new();
    off.watch.sync_prefs(&Prefs {
        watch_live: false,
        ..Prefs::default()
    });
    off.sample(0, &[unknown]);
    assert!(off.watch.alerts().is_empty());
}

#[test]
fn muting_an_app_dismisses_and_silences_it() {
    let mut bench = odd_port();
    let id = bench.alerts("net.odd_port")[0].id;
    bench.watch.mute(id, true);
    assert!(
        bench
            .watch
            .alert(id)
            .is_some_and(|alert| alert.state.is_dismissed())
    );
    let other =
        proc(10, "unknown.exe", Some(UNKNOWN)).flows(vec![out(50001, "203.0.113.9:1337", "")]);
    bench.sample(10, &[other]);
    assert_eq!(
        bench.alerts("net.odd_port").len(),
        1,
        "no new alert while muted"
    );
    assert_eq!(bench.watch.mutes().len(), 1);
}

#[test]
fn a_secret_touch_raises_network_findings() {
    let mut bench = Bench::new();
    let exe = r"C:\Windows\System32\WindowsPowerShell\v1.0\powershell.exe";
    let key = crate::watch::places::canon_str(exe, true);
    bench.watch.mem_mut().secrets.insert(key, at(0));
    let ps = proc(11, "powershell.exe", Some(exe)).flows(vec![out(50001, "203.0.113.6:443", "")]);
    bench.sample(0, &[]);
    bench.sample(5, &[ps]);
    assert_eq!(bench.fired("net.lolbin"), Some(Severity::Medium));
}

#[test]
fn clear_history_keeps_mutes_and_the_off_list() {
    let mut bench = odd_port();
    let id = bench.alerts("net.odd_port")[0].id;
    bench
        .watch
        .set_rule(crate::watch::by_id("net.beacon").expect("rule"), false);
    bench.watch.mute(id, false);
    bench.watch.clear_history();
    assert!(bench.watch.alerts().is_empty());
    assert_eq!(bench.watch.mutes().len(), 1);
    assert!(!bench.watch.rule_on("net.beacon"));
}

/// F.1 bench: 400 processes and 4096 flows in well under a millisecond each.
#[test]
#[ignore = "timing bench; run with --ignored in release"]
fn on_sample_is_fast_for_a_busy_machine() {
    let mut bench = Bench::new();
    let processes: Vec<_> = (0..400u32)
        .map(|i| {
            let flows = (0..10u16)
                .map(|n| out(40000 + n, &format!("198.51.{}.{}:443", i % 200, n + 1), ""))
                .collect();
            proc(
                1000 + i,
                &format!("app{i}.exe"),
                Some(&format!(r"C:\Program Files\App{i}\app{i}.exe")),
            )
            .flows(flows)
        })
        .collect();
    bench.sample(0, &processes);
    let mut spent = std::time::Duration::ZERO;
    for step in 1..=20u64 {
        let set = sweeploom_process::ProcessSnapshotSet {
            captured_at: at(step * 5),
            processes: processes.clone(),
            memory: Default::default(),
            cpu: Default::default(),
            total_rss_bytes: 0,
        };
        bench.flows.ingest(&set);
        let info = crate::watch::SampleInfo {
            bytes: false,
            cadence: std::time::Duration::from_secs(5),
            kind: crate::watch::SampleKind::Full,
        };
        let started = Instant::now();
        bench
            .watch
            .on_sample(&set, &bench.flows, at(step * 5), info);
        spent += started.elapsed();
    }
    let each = spent / 20;
    eprintln!("on_sample: {each:?} per sample");
    // The spec's 1 ms target is for release builds; debug is far slower.
    let limit = if cfg!(debug_assertions) { 50 } else { 1 };
    assert!(each.as_millis() < limit, "{each:?}");
}
