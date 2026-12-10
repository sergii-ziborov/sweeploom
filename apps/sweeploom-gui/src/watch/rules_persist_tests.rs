use std::cell::RefCell;
use std::path::PathBuf;

use crate::watch::fixtures::{Bench, demo, no_files};
use crate::watch::persist::{Hosts, Reading, StartupEntry};
use crate::watch::types::Severity;

thread_local! {
    static NOW: RefCell<Reading> = RefCell::new(Reading::default());
}

fn reader() -> Reading {
    NOW.with(|now| now.borrow().clone())
}

fn set(reading: Reading) {
    NOW.with(|now| *now.borrow_mut() = reading);
}

/// A check at `secs`: one tick starts it (inline), the next diffs it.
fn check(bench: &mut Bench, secs: u64, reading: Reading) {
    set(reading);
    bench.files(secs);
}

fn entry(name: &str, mtime_ms: u64, target: &str) -> StartupEntry {
    StartupEntry {
        name: name.to_owned(),
        mtime_ms,
        size: 64,
        target: Some(demo(target)),
        path: PathBuf::from(demo(&format!(
            r"%R%\Microsoft\Windows\Start Menu\Programs\Startup\{name}"
        ))),
    }
}

fn startup(entries: Vec<StartupEntry>) -> Reading {
    Reading {
        startup: Some(entries),
        ..Reading::default()
    }
}

fn run(values: &[(&str, &str)]) -> Reading {
    let values = values
        .iter()
        .map(|(name, value)| ((*name).to_owned(), demo(value)))
        .collect();
    Reading {
        run: Some(values),
        ..Reading::default()
    }
}

#[test]
fn autostart_fires_for_new_entries_after_the_baseline() {
    let mut bench = Bench::with(no_files, reader);
    let own = entry("SweepLoom.cmd", 1, r"%L%\SweepLoom\sweeploom-gui.exe");
    check(&mut bench, 0, startup(vec![own.clone()]));
    assert_eq!(
        bench.fired("file.autostart"),
        None,
        "the first run only records"
    );
    let evil = entry("evil.cmd", 2, r"%L%\Temp\evil.exe");
    check(&mut bench, 300, startup(vec![own, evil]));
    assert_eq!(bench.fired("file.autostart"), Some(Severity::Medium));
    let alert = bench.alerts("file.autostart")[0];
    assert!(alert.title.contains("evil.cmd"), "{}", alert.title);
    assert_eq!(alert.actor.name, "unknown");
}

#[test]
fn autostart_run_values_are_medium_unless_the_target_is_installed() {
    let mut bench = Bench::with(no_files, reader);
    check(&mut bench, 0, run(&[]));
    check(
        &mut bench,
        300,
        run(&[(r"Run\Updater", r#""~\Downloads\upd.exe" /silent"#)]),
    );
    assert_eq!(bench.fired("file.autostart"), Some(Severity::Medium));
    let mut bench = Bench::with(no_files, reader);
    check(&mut bench, 0, run(&[]));
    check(
        &mut bench,
        300,
        run(&[(r"Run\Tool", r"C:\Program Files\Tool\tool.exe --tray")]),
    );
    assert_eq!(bench.fired("file.autostart"), Some(Severity::Low));
}

#[test]
fn autostart_stays_quiet_for_unchanged_entries_and_sweeploom() {
    let mut bench = Bench::with(no_files, reader);
    let same = || {
        startup(vec![entry(
            "tool.lnk",
            5,
            r"C:\Program Files\Tool\tool.exe",
        )])
    };
    check(&mut bench, 0, same());
    check(&mut bench, 300, same());
    check(&mut bench, 600, run(&[]));
    check(
        &mut bench,
        900,
        run(&[(r"Run\SweepLoom", r"%L%\SweepLoom\sweeploom-gui.exe")]),
    );
    assert_eq!(bench.fired("file.autostart"), None);
}

#[test]
fn checks_run_every_five_minutes_only() {
    let mut bench = Bench::with(no_files, reader);
    check(&mut bench, 0, startup(Vec::new()));
    check(
        &mut bench,
        120,
        startup(vec![entry("early.cmd", 1, r"%L%\Temp\x.exe")]),
    );
    assert_eq!(bench.fired("file.autostart"), None, "not due yet");
    check(
        &mut bench,
        300,
        startup(vec![entry("early.cmd", 1, r"%L%\Temp\x.exe")]),
    );
    assert_eq!(bench.fired("file.autostart"), Some(Severity::Medium));
}

fn hosts(size: u64, lines: &[&str]) -> Reading {
    let lines = lines.iter().map(|line| (*line).to_owned()).collect();
    Reading {
        hosts: Some(Hosts {
            size,
            mtime_ms: size,
            lines,
        }),
        ..Reading::default()
    }
}

#[test]
fn hosts_changes_list_the_added_lines() {
    let mut bench = Bench::with(no_files, reader);
    check(&mut bench, 0, hosts(10, &["127.0.0.1 localhost"]));
    check(&mut bench, 300, hosts(10, &["127.0.0.1 localhost"]));
    assert_eq!(bench.fired("file.hosts"), None, "unchanged");
    check(
        &mut bench,
        600,
        hosts(
            80,
            &[
                "127.0.0.1 localhost",
                "6.6.6.6 bank.example",
                "6.6.6.6 mail.example",
            ],
        ),
    );
    assert_eq!(bench.fired("file.hosts"), Some(Severity::Medium));
    let text = &bench.alerts("file.hosts")[0].evidence[0].text;
    assert!(
        text.contains("6.6.6.6 bank.example") && text.contains("mail.example"),
        "{text}"
    );
    assert!(!text.contains("localhost"), "{text}");
}

fn proxy(server: &str, pac: &str, enable: u32) -> Reading {
    Reading {
        proxy: Some((server.to_owned(), pac.to_owned(), enable)),
        ..Reading::default()
    }
}

#[test]
fn proxy_fires_when_a_server_is_set_after_the_baseline() {
    let mut bench = Bench::with(no_files, reader);
    check(&mut bench, 0, proxy("", "", 0));
    assert_eq!(bench.fired("net.proxy"), None, "the first run only records");
    check(&mut bench, 300, proxy("", "", 0));
    assert_eq!(bench.fired("net.proxy"), None, "unchanged");
    check(&mut bench, 600, proxy("127.0.0.1:8888", "", 1));
    assert_eq!(bench.fired("net.proxy"), Some(Severity::Medium));
}
