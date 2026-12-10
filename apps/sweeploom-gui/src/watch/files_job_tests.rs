use sweeploom_core::ProcessSnapshot;

use super::*;
use crate::watch::TickGate;
use crate::watch::fixtures::{Bench, Build, FOCUSED, batches, held_files, hit, proc};
use crate::watch::rules_file::keep;

fn many(n: u32) -> Vec<ProcessSnapshot> {
    (0..n)
        .map(|i| {
            let exe = format!(r"C:\Program Files\Tool{i}\tool{i}.exe");
            proc(100 + i, &format!("tool{i}.exe"), Some(&exe))
        })
        .collect()
}

#[test]
fn a_rotation_batch_lists_at_most_24_processes_once_a_minute() {
    let mut bench = Bench::with(held_files, Default::default);
    let procs = many(40);
    bench.sample(0, &procs);
    bench.files(0);
    bench.files(30);
    bench.files(60);
    // The second batch takes the 16 not yet listed, then the oldest-listed.
    let seen = batches();
    assert_eq!(seen, vec![(24, true), (24, true)], "{seen:?}");
}

#[test]
fn hot_writers_get_mini_batches_of_at_most_four() {
    let mut bench = Bench::with(held_files, Default::default);
    let writers: Vec<ProcessSnapshot> = many(6).into_iter().map(|p| p.writes(20_000_000)).collect();
    bench.run(0, 15, &writers);
    bench
        .watch
        .tick(None, crate::watch::fixtures::at(15), FOCUSED);
    assert_eq!(batches().first(), Some(&(4, true)));
    bench.files(20);
    bench.files(30);
    let hot: Vec<_> = batches().into_iter().filter(|(n, _)| *n <= 4).collect();
    assert_eq!(hot.len(), 2, "one at 15 s and one at 30 s");
    assert!(
        batches()
            .iter()
            .all(|(n, background)| *n <= 24 && *background)
    );
}

#[test]
fn no_batch_runs_hidden_unfocused_or_under_the_inspector() {
    let gates = [
        TickGate {
            visible: false,
            ..FOCUSED
        },
        TickGate {
            focused: false,
            ..FOCUSED
        },
        TickGate {
            inspector_open: true,
            ..FOCUSED
        },
    ];
    for gate in gates {
        let mut bench = Bench::with(held_files, Default::default);
        bench.sample(0, &many(3));
        bench.watch.tick(None, crate::watch::fixtures::at(0), gate);
        bench.watch.tick(None, crate::watch::fixtures::at(60), gate);
        assert!(batches().is_empty(), "{gate:?}");
    }
}

#[test]
fn system_and_unreadable_processes_are_never_listed() {
    let mut bench = Bench::with(held_files, Default::default);
    let system = proc(10, "svchost.exe", Some(r"C:\Windows\System32\svchost.exe"));
    let elevated = proc(11, "agent.exe", None);
    bench.sample(0, &[system, elevated]);
    bench.files(0);
    assert!(batches().is_empty());
}

#[test]
fn only_sensitive_paths_and_document_writes_are_kept() {
    let places = Places::demo();
    let items = vec![
        hit(r"%L%\Google\Chrome\User Data\Default\Login Data", false),
        hit(r"~\OneDrive - Org\Documents\report.docx", true),
        hit(r"~\OneDrive - Org\Documents\read-only.docx", false),
        hit(r"C:\Windows\System32\kernel32.dll", false),
        hit(r"%L%\Temp\scratch.tmp", true),
    ];
    let kept = keep(items, &places);
    let names: Vec<String> = kept
        .iter()
        .map(|held| held.path.display().to_string())
        .collect();
    assert_eq!(kept.len(), 2, "{names:?}");
    assert!(kept[0].class.is_some());
    assert!(kept[1].write && kept[1].class.is_none());
}

#[test]
fn the_meta_pass_does_at_most_64_lookups() {
    let dir = std::env::temp_dir().join("sweeploom-watch-meta-test");
    let exes = (0..100)
        .map(|i| (format!("x{i}"), dir.join(format!("missing{i}.exe"))))
        .collect();
    let roots = (0..10)
        .map(|i| (format!("d{i}"), dir.join(format!("d{i}"))))
        .collect();
    let job = Job {
        keys: Vec::new(),
        limits: Limits::default(),
        hot: None,
        meta: MetaAsk { exes, roots },
    };
    let reply = run(job, &Places::demo(), |_, _, _| {});
    assert_eq!(reply.exes.len() + reply.roots.len(), META_MAX);
    assert!(
        reply
            .exes
            .iter()
            .all(|(_, meta)| meta.exists == Some(false))
    );
}

#[test]
fn listings_that_fail_count_as_not_covered() {
    let reply = run(
        Job {
            keys: vec![ProcessKey::new(1, None), ProcessKey::new(2, None)],
            limits: Limits::default(),
            hot: None,
            meta: MetaAsk::default(),
        },
        &Places::demo(),
        |keys, _, sink| {
            sink(keys[0], Listing::Denied(sweeploom_procio::Access::Elevated));
            sink(keys[1], Listing::Unsupported("no"));
        },
    );
    assert_eq!(reply.not_covered, 2);
    assert!(reply.lists.is_empty());
}
