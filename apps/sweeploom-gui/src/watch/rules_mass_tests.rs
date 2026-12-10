//! F.1 `file.mass_write`: hot writers, mini-batches and document folders.

use sweeploom_core::{ProcessSafetyClass, ProcessSnapshot};
use sweeploom_procio::OpenFile;

use crate::watch::fixtures::{Bench, Build, held_files, hit, hold, proc};
use crate::watch::types::Severity;

const UNKNOWN: &str = r"C:\Program Files\Unknown\unknown.exe";
fn docs(n: usize, dir: &str) -> Vec<OpenFile> {
    (0..n)
        .map(|i| hit(&format!(r"{dir}\file{i}.docx"), true))
        .collect()
}

const DOCS: &str = r"~\OneDrive - Org\Documents";

/// Samples every 5 s at `rate` bytes/s; file work every 15 s from 15 s on.
fn rewrite_in(
    mut bench: Bench,
    process: ProcessSnapshot,
    files: Vec<OpenFile>,
    rate: u64,
) -> Bench {
    let process = process.writes(rate * 5);
    hold(process.pid, files);
    for secs in (0..=75).step_by(5) {
        bench.sample(secs, std::slice::from_ref(&process));
        if secs >= 15 && secs % 15 == 0 {
            bench.files(secs);
        }
    }
    bench
}

fn rewrite(process: ProcessSnapshot, files: Vec<OpenFile>, rate: u64) -> Bench {
    rewrite_in(
        Bench::with(held_files, Default::default),
        process,
        files,
        rate,
    )
}

#[test]
fn mass_write_fires_for_a_hot_stranger_rewriting_documents() {
    let unknown = proc(10, "unknown.exe", Some(UNKNOWN));
    let bench = rewrite(unknown, docs(6, DOCS), 4_000_000);
    assert_eq!(bench.fired("file.mass_write"), Some(Severity::Medium));
    let dropped = proc(10, "unknown.exe", Some(r"~\Downloads\unknown.exe"));
    assert_eq!(
        rewrite(dropped, docs(6, DOCS), 4_000_000).fired("file.mass_write"),
        Some(Severity::High)
    );
}

#[test]
fn mass_write_stays_quiet_for_projects_tools_sync_and_slow_or_few_writes() {
    let mut bench = Bench::with(held_files, Default::default);
    let repo = crate::watch::places::canon_str(
        &crate::watch::fixtures::demo(&format!(r"{DOCS}\GitHub\repo")),
        true,
    );
    bench.watch.mem_mut().roots.insert(repo, true);
    let unknown = proc(10, "unknown.exe", Some(UNKNOWN));
    let bench = rewrite_in(
        bench,
        unknown,
        docs(6, &format!(r"{DOCS}\GitHub\repo")),
        4_000_000,
    );
    assert_eq!(bench.fired("file.mass_write"), None, "project root");
    let cargo = proc(11, "cargo.exe", Some(r"~\.cargo\bin\cargo.exe"))
        .class(ProcessSafetyClass::DeveloperTool);
    let cases = [
        (cargo, 6),
        (
            proc(12, "7zFM.exe", Some(r"C:\Program Files\7-Zip\7zFM.exe")),
            6,
        ),
        (
            proc(
                13,
                "OneDrive.exe",
                Some(r"%L%\Microsoft\OneDrive\OneDrive.exe"),
            ),
            6,
        ),
        (proc(14, "unknown.exe", Some(UNKNOWN)), 4),
    ];
    for (case, n) in cases {
        let name = case.name.clone();
        assert_eq!(
            rewrite(case, docs(n, DOCS), 3_000_000).fired("file.mass_write"),
            None,
            "{name}"
        );
    }
    let mut background = Bench::with(held_files, Default::default);
    background.kind = crate::watch::SampleKind::Background;
    let writer = proc(15, "unknown.exe", Some(UNKNOWN)).writes(20_000_000);
    hold(15, docs(6, DOCS));
    for secs in [0, 30, 60, 90] {
        background.sample(secs, std::slice::from_ref(&writer));
        background.files(secs);
    }
    assert_eq!(background.fired("file.mass_write"), None, "background");
}

#[test]
fn mass_write_counts_documents_whose_folder_was_not_looked_up_yet() {
    // A rewrite that moves on to a new folder every batch: each folder is
    // unknown when its file is first seen, and the encryptor is gone by the
    // time the answer arrives.
    let mut bench = Bench::with(held_files, Default::default);
    let writer = proc(10, "unknown.exe", Some(UNKNOWN)).writes(4_000_000 * 5);
    for secs in (0..=120).step_by(5) {
        bench.sample(secs, std::slice::from_ref(&writer));
        if secs >= 15 && secs % 15 == 0 {
            hold(10, docs(1, &format!(r"{DOCS}\project-{secs}")));
            bench.files(secs);
        }
    }
    assert_eq!(bench.fired("file.mass_write"), Some(Severity::Medium));
}
