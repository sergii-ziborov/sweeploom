//! Live writers run on live state, so a rewound screen never moves.

use std::time::SystemTime;

use sweeploom_rewind::{FakeShape, FakeTimeline};
use sweeploom_session::{AttributionRoots, sessions_from_snapshot};

use super::*;
use crate::app::for_tests;

fn fake() -> FakeTimeline {
    let shape = FakeShape {
        procs: 24,
        flows: 10,
        ..FakeShape::default()
    };
    FakeTimeline::demo(SystemTime::now(), shape)
}

/// An app showing `fake.samples[at]`, paused, with its live state in the stash.
fn paused_app(fake: &FakeTimeline, at: usize) -> SweepLoomApp {
    let mut app = for_tests();
    let mut snapshot = fake.samples[at].snapshot.clone();
    app.sessions = sessions_from_snapshot(&mut snapshot, &AttributionRoots::default());
    app.snapshot = Some(snapshot);
    crate::rewind::pause(&mut app);
    assert!(app.rewind.is_rewound());
    app
}

fn fetch(kind: SampleKind, snapshot: ProcessSnapshotSet) -> LiveFetch {
    LiveFetch {
        sampler: ProcessSampler::new(),
        snapshot: Some(snapshot),
        kind,
    }
}

fn shown(app: &SweepLoomApp) -> SystemTime {
    app.snapshot.as_ref().expect("shown").captured_at
}

fn live_at(app: &SweepLoomApp) -> SystemTime {
    crate::rewind::live(app).snapshot.expect("live").captured_at
}

#[test]
fn every_live_writer_goes_through_with_live() {
    let fake = fake();
    let mut app = paused_app(&fake, 100);
    let (shown_before, epoch) = (shown(&app), app.net.flows.epoch);
    let ctx = egui::Context::default();
    for (n, kind) in [
        SampleKind::Full,
        SampleKind::WatchOnly,
        SampleKind::Background,
    ]
    .into_iter()
    .enumerate()
    {
        let next = fake.samples[101 + n].snapshot.clone();
        let live_flows = crate::rewind::live(&app).flows.epoch;
        let (tx, rx) = crossbeam_channel::bounded(1);
        tx.send(fetch(kind, next.clone())).expect("send");
        app.live_rx = Some(rx);
        assert!(!app.poll_live(&ctx), "the sample was taken");
        assert_eq!(
            shown(&app),
            shown_before,
            "{kind:?} left the shown moment alone"
        );
        assert_eq!(
            app.net.flows.epoch, epoch,
            "{kind:?} left the shown flows alone"
        );
        assert_ne!(
            crate::rewind::live(&app).flows.epoch,
            live_flows,
            "{kind:?} fed the live flows"
        );
        if kind == SampleKind::Full {
            assert_eq!(
                live_at(&app),
                next.captured_at,
                "a full sample installs into live state"
            );
        }
    }
    assert!(app.rewind.is_rewound());
}

#[test]
fn a_wake_up_sample_installs_into_live_state_too() {
    let fake = fake();
    let mut app = paused_app(&fake, 100);
    let shown_before = shown(&app);
    let live_before = live_at(&app);
    app.refresh_now();
    assert_eq!(shown(&app), shown_before);
    assert_ne!(live_at(&app), live_before, "refresh_now sampled live");
}

/// A hidden Background sample, delivered as the sampler thread would.
fn hidden_background(app: &mut SweepLoomApp, snapshot: Option<ProcessSnapshotSet>) {
    let (tx, rx) = crossbeam_channel::bounded(1);
    tx.send(LiveFetch {
        sampler: ProcessSampler::new(),
        snapshot,
        kind: SampleKind::Background,
    })
    .expect("send");
    app.live_rx = Some(rx);
    assert!(!app.poll_live(&egui::Context::default()));
}

#[test]
fn a_tray_sample_for_the_timeline_alone_never_reaches_watch() {
    let snapshot = fake().samples[1].snapshot.clone();
    let mut app = for_tests();
    app.watch = crate::watch::Watch::live_for_tests();
    app.hidden = true;
    app.prefs.watch_live = true;
    app.prefs.watch_background = false;
    let (light, epoch) = (app.watch.last_light(), app.net.flows.epoch);
    hidden_background(&mut app, Some(snapshot.clone()));
    assert_eq!(app.watch.last_light(), light, "Watch did not read it");
    assert_eq!(app.net.flows.epoch, epoch, "no flows were ingested");
    hidden_background(&mut app, None);
    assert_eq!(
        app.watch.last_light(),
        light,
        "a failure sets no Watch timer"
    );

    // With Watch in the background the same sample is Watch's own.
    app.prefs.watch_background = true;
    hidden_background(&mut app, Some(snapshot));
    assert!(app.watch.last_light().is_some(), "Watch read it");
}
