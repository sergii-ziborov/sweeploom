//! What the timeline is told after each live sample, and what it is offered.

use std::time::UNIX_EPOCH;

use sweeploom_rewind::{Config, Control, Handle, RecordKind, Snap};

use super::seam_tests::{fake_app, small};
use super::*;
use crate::watch::SampleKind;

fn level_after(app: &mut SweepLoomApp, kind: SampleKind) {
    let at = app.snapshot.as_ref().map(|snapshot| snapshot.captured_at);
    after_sample(app, &kind, at);
}

#[test]
fn roots_are_sent_only_when_they_change() {
    let (mut app, _) = fake_app();
    level_after(&mut app, SampleKind::Full);
    level_after(&mut app, SampleKind::Full);
    assert_eq!(app.rewind.feed.sent.roots, 1);
    app.project_roots
        .push(std::env::temp_dir().join("a-new-project"));
    level_after(&mut app, SampleKind::Full);
    level_after(&mut app, SampleKind::WatchOnly);
    assert_eq!(app.rewind.feed.sent.roots, 2, "light samples send no roots");
}

#[test]
fn scores_follow_full_samples_only() {
    let (mut app, _) = fake_app();
    level_after(&mut app, SampleKind::WatchOnly);
    level_after(&mut app, SampleKind::Background);
    assert_eq!(app.rewind.feed.sent.scores, 0);
    level_after(&mut app, SampleKind::Full);
    assert_eq!(app.rewind.feed.sent.scores, 1);
}

#[test]
fn alerts_that_fire_after_the_timeline_started_are_sent_once() {
    let (mut app, _) = fake_app();
    let key = app.snapshot.as_ref().expect("live").processes[0].key;
    let fired =
        crate::watch::demo::alerts(&[(key, "node.exe".to_owned())], &["example.com".to_owned()]);
    assert!(!fired.is_empty());
    app.watch.inject_fake(fired);
    level_after(&mut app, SampleKind::WatchOnly);
    assert_eq!(
        app.rewind.feed.sent.alerts, 0,
        "alerts older than the timeline are not replayed"
    );
    app.rewind.feed.last_alert = UNIX_EPOCH;
    level_after(&mut app, SampleKind::WatchOnly);
    let sent = app.rewind.feed.sent.alerts;
    assert!(sent > 0);
    level_after(&mut app, SampleKind::WatchOnly);
    assert_eq!(app.rewind.feed.sent.alerts, sent, "each alert goes once");
}

fn inline_offer(keep_tray: bool) -> (Handle<crate::netview::FlowHistory>, Offer) {
    let handle = Handle::inline(Config::new(600, 64), crate::netview::FlowReplay::default());
    let offer = Offer {
        tap: handle.tap(),
        keep_tray,
    };
    (handle, offer)
}

fn frames(handle: &Handle<crate::netview::FlowHistory>) -> usize {
    handle.shared().lock().expect("shared").stats.frames
}

#[test]
fn a_tray_sample_is_never_offered_with_clear_and_is_light_with_keep() {
    let snapshot = small().samples[0].snapshot.clone();
    let (mut clear, offer) = inline_offer(false);
    for kind in [
        SampleKind::Full,
        SampleKind::WatchOnly,
        SampleKind::Background,
    ] {
        let mut sample = snapshot.clone();
        sample.captured_at += std::time::Duration::from_secs(10 * (kind as u64));
        offer.send(&sample, kind);
        clear.pump();
    }
    assert_eq!(frames(&clear), 2, "Background is not offered");

    let (mut keep, offer) = inline_offer(true);
    let mut tray = snapshot.clone();
    tray.captured_at += std::time::Duration::from_secs(60);
    offer.send(&tray, SampleKind::Background);
    keep.pump();
    assert_eq!(frames(&keep), 1);
    keep.send(Control::Materialize {
        seq: 1,
        at: tray.captured_at,
        snap: Snap::AtOrBefore,
    });
    keep.pump();
    assert_eq!(keep.poll().expect("moment").kind, RecordKind::Light);
}

#[test]
fn recording_off_or_inert_offers_nothing() {
    let off = Rewind::inert().tap(&RewindPrefs::default(), true);
    assert!(!off.tap.is_on());
    let mut rewind = Rewind::new(&RewindPrefs::default());
    let disabled = RewindPrefs {
        enabled: false,
        ..RewindPrefs::default()
    };
    assert!(!rewind.tap(&disabled, true).tap.is_on());
    assert!(rewind.handle.is_none(), "Off never starts the worker");
    assert!(
        !rewind.tap(&RewindPrefs::default(), false).tap.is_on(),
        "hidden at launch: no worker yet"
    );
    assert!(rewind.handle.is_none());
    let on = rewind.tap(&RewindPrefs::default(), true);
    assert!(on.tap.is_on() && rewind.handle.is_some());
    rewind.stop();
}
