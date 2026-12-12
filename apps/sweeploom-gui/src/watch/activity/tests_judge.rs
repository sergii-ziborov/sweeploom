//! The activity rules end to end, through the Watch engine (C.2 activity tests 7-9, 11, 12, 14).

use sweeploom_core::{ProcessSafetyClass, ProcessSnapshot};

use super::super::super::SampleKind;
use super::super::super::fixtures::{Bench, Build, at, proc};
use super::super::Touched;
use super::*;

/// MB per 5-s sample.
const MB: u64 = 1_000_000;

fn writer(pid: u32, name: &str, exe: &str, mb_per_sample: u64) -> ProcessSnapshot {
    let p = proc(pid, name, Some(exe)).writes(mb_per_sample * MB);
    if name == "cargo.exe" {
        p.class(ProcessSafetyClass::DeveloperTool)
    } else {
        p
    }
}

fn reader(pid: u32, name: &str, exe: &str, mb_per_sample: u64) -> ProcessSnapshot {
    let mut p = proc(pid, name, Some(exe));
    p.disk_read_delta = mb_per_sample * MB;
    p
}

/// 35 minutes of a steady 5 MB/s writer: every bucket it needs is ready.
fn learned(apps: &[(u32, &str, &str)]) -> Bench {
    let mut bench = Bench::new();
    let quiet: Vec<ProcessSnapshot> = apps
        .iter()
        .map(|(pid, n, e)| writer(*pid, n, e, 25))
        .collect();
    bench.run(0, 2100, &quiet);
    assert!(bench.alerts("app.spike").is_empty() && bench.alerts("app.trend").is_empty());
    bench
}

/// The same apps writing `mb` per sample for a minute.
fn burst(bench: &mut Bench, apps: &[(u32, &str, &str)], mb: u64) {
    let loud: Vec<ProcessSnapshot> = apps
        .iter()
        .map(|(pid, n, e)| writer(*pid, n, e, mb))
        .collect();
    bench.run(2105, 2165, &loud);
}

const FOO: (u32, &str, &str) = (10, "foo.exe", r"%L%\Foo\foo.exe");

#[test]
fn a_write_spike_fires_names_the_ratio_and_nudges_the_app() {
    let mut bench = learned(&[FOO]);
    burst(&mut bench, &[FOO], 500);
    let alerts = bench.alerts("app.spike");
    assert_eq!(alerts.len(), 1, "{alerts:?}");
    let alert = alerts[0];
    assert!(
        alert
            .title
            .starts_with("foo.exe: write jumped to 100 MB/s ("),
        "{}",
        alert.title
    );
    assert!(alert.title.contains("x its usual"), "{}", alert.title);
    assert_eq!(
        (alert.target.as_str(), alert.severity),
        ("write", Severity::Low)
    );
    let key = writer(FOO.0, FOO.1, FOO.2, 0).key;
    assert!(
        bench.watch.mem.nudged.contains_key(&key),
        "a write spike nudges the app"
    );
}

#[test]
fn background_samples_and_gaps_make_no_points() {
    let mut bench = learned(&[FOO]);
    bench.kind = SampleKind::Background;
    burst(&mut bench, &[FOO], 500);
    assert!(
        bench.alerts("app.spike").is_empty(),
        "background samples are never judged"
    );
    bench.kind = SampleKind::Full;
    let loud = [writer(FOO.0, FOO.1, FOO.2, 500)];
    for secs in (2200..2600).step_by(20) {
        bench.sample(secs, &loud);
    }
    assert!(
        bench.alerts("app.spike").is_empty(),
        "every point spans a gap"
    );
}

#[test]
fn the_dev_set_and_verified_backup_tools_are_skipped() {
    let cargo = (20, "cargo.exe", r"~\.cargo\bin\cargo.exe");
    let mut bench = learned(&[cargo]);
    burst(&mut bench, &[cargo], 2500);
    assert!(
        bench.alerts("app.spike").is_empty(),
        "cargo is in the dev set"
    );
    let onedrive = (21, "OneDrive.exe", r"%L%\Microsoft\OneDrive\OneDrive.exe");
    let mut bench = learned(&[onedrive]);
    burst(&mut bench, &[onedrive], 2500);
    assert!(
        bench.alerts("app.spike").is_empty(),
        "Verified SYNC_BACKUP writes are expected"
    );
}

#[test]
fn a_burst_across_many_apps_is_skipped_and_noted() {
    let names: Vec<(u32, String, String)> = (0..10)
        .map(|n| {
            (
                100 + n,
                format!("app{n}.exe"),
                format!(r"%L%\App{n}\app{n}.exe"),
            )
        })
        .collect();
    let apps: Vec<(u32, &str, &str)> = names
        .iter()
        .map(|(p, n, e)| (*p, n.as_str(), e.as_str()))
        .collect();
    let mut bench = learned(&apps);
    burst(&mut bench, &apps, 500);
    assert!(
        bench.alerts("app.spike").is_empty(),
        "plain spikes in a storm are dropped"
    );
    let line = bench.watch.activity.status_line().unwrap_or_default();
    assert!(
        line.starts_with("Skipped a burst across 10 apps at "),
        "{line}"
    );
}

#[test]
fn the_ransom_shape_counts_two_steps() {
    let mut bench = learned(&[FOO]);
    let key = writer(FOO.0, FOO.1, FOO.2, 0).key;
    let touched = Touched {
        docs_write: 6,
        ..Touched::default()
    };
    bench.watch.activity.on_files(&[(key, touched)], at(2100));
    burst(&mut bench, &[FOO], 500);
    let alert = bench.alerts("app.spike")[0];
    assert_eq!(alert.severity, Severity::High, "Low + 2");
    let text = &alert.evidence[0].text;
    assert!(
        text.contains("open for writing (ransomware shape)"),
        "{text}"
    );
}

#[test]
fn snooze_and_relearn_quiet_one_app() {
    let mut bench = learned(&[FOO]);
    let key = writer(FOO.0, FOO.1, FOO.2, 0).key;
    let actor_key = bench
        .watch
        .activity
        .actors
        .get(&key)
        .cloned()
        .expect("the app is known");
    bench
        .watch
        .activity
        .snooze(&actor_key, Metric::Write, at(9999));
    burst(&mut bench, &[FOO], 500);
    assert!(bench.alerts("app.spike").is_empty(), "snoozed");
    assert!(
        bench
            .watch
            .activity
            .brain
            .bases
            .get(&actor_key, Metric::Write)
            .is_some()
    );
    bench.watch.activity.relearn(Some(&actor_key));
    assert!(
        bench
            .watch
            .activity
            .brain
            .bases
            .get(&actor_key, Metric::Write)
            .is_none()
    );
}

/// Reads 10 MB/s for 100 s while holding files on `E:` (or working there); `None` when silent.
fn bulk(p: &ProcessSnapshot, held: bool, sends: bool) -> Option<(Severity, String)> {
    let mut bench = Bench::new();
    let mut quiet = p.clone();
    quiet.disk_read_delta = 0;
    bench.run(0, 100, std::slice::from_ref(&quiet));
    bench.watch.places.removable = vec!["e:".to_owned()];
    if held {
        let touched = Touched {
            removable: vec![("E:".to_owned(), 3)],
            ..Touched::default()
        };
        bench.watch.activity.on_files(&[(p.key, touched)], at(100));
    }
    for (n, secs) in (105..=200).step_by(5).enumerate() {
        let mut now = p.clone();
        if sends {
            now.network.byte_rate_available = true;
            now.network.observed_tx_bytes = n as u64 * 2 * MB;
        }
        bench.sample(secs, &[now]);
    }
    bench
        .alerts("file.usb_bulk")
        .first()
        .map(|a| (a.severity, a.title.clone()))
}

#[test]
fn bulk_reads_off_a_stick_fire_for_an_unknown_reader_only() {
    let unknown = reader(30, "grab.exe", r"%L%\Grab\grab.exe", 50);
    let (severity, title) = bulk(&unknown, true, false).expect("an unknown reader fires");
    assert_eq!(severity, Severity::Medium);
    assert!(
        title.starts_with("grab.exe is reading a removable drive in bulk (10 MB/s)"),
        "{title}"
    );
    assert_eq!(
        bulk(&unknown, false, false),
        None,
        "no files on the stick, no cwd there"
    );
    let explorer = reader(31, "explorer.exe", r"C:\Windows\explorer.exe", 50);
    assert_eq!(
        bulk(&explorer, true, false),
        None,
        "Explorer copying is expected"
    );
    let own = reader(32, "tool.exe", r"E:\tool.exe", 50);
    assert_eq!(
        bulk(&own, true, false),
        None,
        "app.usb_exec covers a program on the stick"
    );
    let sender = reader(33, "send.exe", r"%L%\Send\send.exe", 50);
    assert_eq!(
        bulk(&sender, true, true).map(|f| f.0),
        Some(Severity::High),
        "copy and send"
    );
    let mut walk = reader(34, "walk.exe", r"%L%\Walk\walk.exe", 50);
    walk.cwd = Some(r"E:\photos".into());
    assert!(
        bulk(&walk, false, false).is_some(),
        "a working folder on the stick counts"
    );
}
