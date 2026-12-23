//! Headless renders of the Disk tab: every open-files state says its sentence.

use std::collections::HashSet;
use std::path::Path;
use std::time::Instant;

use sweeploom_procio::{Access, Listing};

use super::disk::DiskView;
use super::disk_job::STORE_NOTE;
use super::disk_state::{self, Files, Issue, Ready};
use super::fixtures;
use super::io_series::Series;
use super::io_track::IoState;
use super::render_tests::render;

fn ready_io() -> IoState {
    IoState::Ready {
        read_total: crate::format::gb(12) / 5,
        write_total: crate::format::mb(800),
        rates: Some((crate::format::mb(14) as f64, crate::format::mb(3) as f64)),
        unreadable: 0,
        count: 1,
    }
}

fn view<'a>(
    files: Files,
    io: IoState,
    expanded: &'a HashSet<std::path::PathBuf>,
    home: &'a Path,
) -> DiskView<'a> {
    DiskView {
        io,
        series: Series::default(),
        files,
        exe: Some(Path::new("tools/node")),
        cwd: None,
        home,
        expanded,
        filter: "",
        age: None,
        capped: None,
        busy: false,
        whole_session: false,
    }
}

fn draw_disk(files: Files, io: IoState) -> String {
    let expanded = HashSet::new();
    let home = Path::new("home");
    render(|ui| {
        let v = view(files.clone(), io.clone(), &expanded, home);
        super::disk::draw(ui, &v, crate::widgets::fit::Tier::Roomy, &mut Vec::new());
    })
}

#[test]
fn files_states_each_say_one_sentence() {
    let cases: Vec<(Files, &str)> = vec![
        (
            Files::Loading { done: 0, total: 1 },
            "Reading open handles…",
        ),
        (
            Files::Loading {
                done: 12,
                total: 32,
            },
            "Reading 12 of 32…",
        ),
        (Files::Denied(Access::Protected), "protects this process"),
        (
            Files::Denied(Access::Elevated),
            "Restart SweepLoom as administrator",
        ),
        (Files::Denied(Access::OtherUser), "belongs to another user"),
        (Files::Denied(Access::Other(5)), "code 5"),
        (
            Files::Unsupported(STORE_NOTE),
            "Open files need the full edition.",
        ),
        (
            Files::Unsupported("Open files are not available on this system."),
            "not available on this OS yet",
        ),
        (
            Files::Unsupported(
                "Paused: handles stopped responding. Restart SweepLoom to try again.",
            ),
            "Paused: handles stopped responding",
        ),
        (Files::NotRunning, "only available for running processes"),
    ];
    for (files, expect) in cases {
        let text = draw_disk(files, IoState::Loading);
        assert!(text.contains(expect), "missing {expect:?} in {text}");
    }
}

#[test]
fn io_and_files_are_independent() {
    let denied = draw_disk(Files::Denied(Access::Elevated), ready_io());
    assert!(
        denied.contains("Read total") && denied.contains("2.4 GB"),
        "{denied}"
    );
    assert!(denied.contains("14.0 MB/s"), "{denied}");
    assert!(
        denied.contains("Restart SweepLoom as administrator"),
        "{denied}"
    );
    let unreadable = draw_disk(
        Files::NotRunning,
        IoState::NotReadable(
            "This process belongs to another user; its I/O counters can't be read.".into(),
        ),
    );
    assert!(unreadable.contains("Not readable"), "{unreadable}");
    assert!(
        unreadable.contains("I/O counters can't be read"),
        "{unreadable}"
    );
    assert!(
        !unreadable.contains("I/O, last 5 min"),
        "the graph is hidden"
    );
}

#[test]
fn a_loading_io_area_never_draws_zero() {
    let text = draw_disk(Files::Loading { done: 0, total: 1 }, IoState::Loading);
    assert!(text.contains('…') && !text.contains(" 0 B"), "{text}");
}

#[test]
fn a_listing_shows_folders_chips_and_the_mapped_modules_note() {
    let Listing::Files { items, .. } = fixtures::listing() else {
        unreachable!()
    };
    let ready = Ready {
        items: items
            .into_iter()
            .map(|file| super::disk_tree::Item {
                file,
                owner: None,
                observation: (1, 1),
            })
            .collect(),
        ..Ready::default()
    };
    let text = draw_disk(Files::Ready(ready), ready_io());
    assert!(
        text.contains("Open files") && text.contains("folders"),
        "{text}"
    );
    assert!(text.contains("open for write"), "{text}");
    assert!(text.contains("held open"), "{text}");
    assert!(text.contains("Mapped modules"), "{text}");
    assert!(text.contains("I/O, last 5 min"), "{text}");
}

#[test]
fn file_rows_show_how_often_the_path_was_observed_open() {
    let ready = Ready {
        items: vec![super::disk_tree::Item {
            file: sweeploom_procio::OpenFile {
                path: "work/a.txt".into(),
                kind: sweeploom_procio::OpenKind::File,
                read: true,
                write: false,
            },
            owner: None,
            observation: (1, 2),
        }],
        ..Ready::default()
    };
    let expanded = HashSet::from([std::path::PathBuf::from("work")]);
    let home = Path::new("home");
    let text = render(|ui| {
        let v = view(Files::Ready(ready.clone()), ready_io(), &expanded, home);
        super::disk::draw(ui, &v, crate::widgets::fit::Tier::Roomy, &mut Vec::new());
    });
    assert!(text.contains("seen 1/2 refreshes"), "{text}");
    assert!(!text.contains("1/2 reads"), "{text}");
}

#[test]
fn partial_and_truncated_listings_carry_a_caveat() {
    let items = vec![super::disk_tree::Item {
        file: sweeploom_procio::OpenFile {
            path: "work/a.txt".into(),
            kind: sweeploom_procio::OpenKind::File,
            read: true,
            write: false,
        },
        owner: Some("node · 18244".to_owned()),
        observation: (1, 1),
    }];
    let ready = Ready {
        items,
        truncated: true,
        timed_out: true,
        issues: vec![
            ("node · 18260".to_owned(), Issue::Denied(Access::OtherUser)),
            ("esbuild · 18301".to_owned(), Issue::TimedOut),
        ],
        reading: Some((12, 32)),
    };
    let text = draw_disk(Files::Ready(ready), IoState::Loading);
    assert!(text.contains("Stopped after 4 s"), "{text}");
    assert!(text.contains("Showing the first 1 open files"), "{text}");
    assert!(text.contains("node · 18260: denied"), "{text}");
    assert!(text.contains("esbuild · 18301: timed out"), "{text}");
    assert!(text.contains("Reading 12 of 32…"), "{text}");
}

#[test]
fn collect_merges_members_and_names_the_refusals() {
    use super::disk_job::DiskJob;
    let (a, b) = (super::tests::key(1), super::tests::key(2));
    let members = vec![(a, "node · 1".to_owned()), (b, "esbuild · 2".to_owned())];
    let mut job = DiskJob::with_runner(std::sync::Arc::new(|_, _, _| {}), false);
    assert!(matches!(
        disk_state::collect(&job, &members, true, true),
        Files::Loading { total: 2, .. }
    ));
    assert!(matches!(
        disk_state::collect(&job, &members, true, false),
        Files::NotRunning
    ));
    let at = Instant::now();
    job.inject(
        a,
        super::DiskEntry {
            listing: fixtures::listing(),
            at,
        },
    );
    job.inject(
        b,
        super::DiskEntry {
            listing: Listing::Denied(Access::OtherUser),
            at,
        },
    );
    let Files::Ready(ready) = disk_state::collect(&job, &members, true, true) else {
        panic!("one readable member makes a list");
    };
    assert_eq!(ready.items.len(), 5);
    assert_eq!(ready.items[0].owner.as_deref(), Some("node · 1"));
    assert_eq!(
        ready.issues,
        vec![("esbuild · 2".to_owned(), Issue::Denied(Access::OtherUser))]
    );
    // A single refused member is a state, not a list.
    let only_b = vec![(b, "esbuild · 2".to_owned())];
    assert!(matches!(
        disk_state::collect(&job, &only_b, false, true),
        Files::Denied(Access::OtherUser)
    ));
}
