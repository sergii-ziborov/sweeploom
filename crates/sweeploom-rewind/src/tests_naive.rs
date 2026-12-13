//! `NaiveStore` is the reference model: it must give back what was recorded.

use std::time::{Duration, SystemTime};

use sweeploom_session::{AttributionRoots, sessions_from_snapshot};

use crate::frame::{FrameIn, LastScores, sessions_of};
use crate::naive::NaiveStore;
use crate::store::Store;
use crate::{
    AlertNote, Config, Event, EventKind, EventLog, FakeShape, FakeTimeline, Level, Lifetimes,
    Presence, Subject,
};

fn small() -> FakeTimeline {
    let shape = FakeShape {
        procs: 24,
        flows: 10,
        ..FakeShape::default()
    };
    FakeTimeline::demo(SystemTime::now(), shape)
}

fn frames(fake: &FakeTimeline) -> Vec<FrameIn> {
    let roots = AttributionRoots::default();
    let last = LastScores::new();
    let pairs = fake.samples.iter().zip(&fake.hosts);
    pairs
        .map(|(sample, host)| {
            let mut frame = FrameIn::from_sample(sample.clone(), &roots, &last);
            frame.host = host.host;
            frame
        })
        .collect()
}

fn events(log: &EventLog) -> Vec<Event> {
    log.buf()
        .published()
        .iter()
        .flat_map(|c| c.iter().cloned())
        .collect()
}

#[test]
fn materialize_returns_what_was_recorded_at_every_time() {
    let fake = small();
    let roots = AttributionRoots::default();
    let mut store = NaiveStore::new();
    for frame in frames(&fake) {
        store.record(frame);
    }
    for (sample, host) in fake.samples.iter().zip(&fake.hosts) {
        let at = sample.snapshot.captured_at;
        let (frame, tail) = store.materialize(at, None).expect("frame");
        let mut grouped = sample.snapshot.clone();
        let mut sessions = sessions_from_snapshot(&mut grouped, &roots);
        assert_eq!(frame.at, at);
        assert!(frame.snapshot.processes == grouped.processes);
        assert!(frame.snapshot.memory == sample.snapshot.memory);
        assert!(frame.snapshot.cpu == sample.snapshot.cpu);
        assert_eq!(
            frame.snapshot.total_rss_bytes,
            sample.snapshot.total_rss_bytes
        );
        assert!(frame.host == host.host);
        let mut rebuilt = sessions_of(&frame);
        // `build_session` stamps "busy now" with the wall clock; the stored score wins.
        for session in rebuilt.iter_mut().chain(sessions.iter_mut()) {
            session.observed_last_activity = None;
        }
        assert!(rebuilt == sessions, "sessions at {at:?}");
        assert!(tail.cpu.len() <= 60);
        assert_eq!(
            tail.cpu.last().copied(),
            Some(sample.snapshot.cpu.usage_percent)
        );
        assert_eq!(tail.cores.len(), 16);
    }
}

#[test]
fn a_time_before_the_first_frame_lands_on_the_first_and_the_open_frame_counts() {
    let fake = small();
    let mut all = frames(&fake);
    let open = all.pop().expect("frame");
    let mut store = NaiveStore::new();
    for frame in all {
        store.record(frame);
    }
    let first = fake.samples[0].snapshot.captured_at;
    let (frame, _) = store
        .materialize(first - Duration::from_secs(99), None)
        .expect("oldest");
    assert_eq!(frame.at, first);
    let (frame, tail) = store.materialize(open.at, Some(&open)).expect("open");
    assert_eq!(frame.at, open.at);
    assert_eq!(tail.cpu.len(), 60);
}

#[test]
fn the_window_and_the_cap_evict_the_oldest_first() {
    let fake = small();
    let mut store = NaiveStore::new();
    for frame in frames(&fake) {
        store.record(frame);
    }
    let newest = fake.now;
    let out = store.evict(newest, &Config::new(60, 64));
    assert!(out.frames > 100 && out.cut_by_cap.is_none());
    let oldest = store.oldest().expect("kept");
    assert!(oldest >= newest - Duration::from_secs(60));
    let before = store.times().len();
    let tight = Config {
        cap_bytes: store.bytes() / 2,
        ..Config::new(60, 64)
    };
    let out = store.evict(newest, &tight);
    assert!(out.frames > 0 && out.cut_by_cap.is_some());
    assert!(store.times().len() < before);
    assert!(store.bytes() <= tight.cap_bytes);
    store.clear();
    assert_eq!((store.bytes(), store.times().len()), (0, 0));
}

fn near(at_ms: u64, fake: &FakeTimeline, secs: u64, slack: u64) -> bool {
    let want = crate::unix_ms(fake.ago(secs));
    at_ms.abs_diff(want) <= slack * 1000
}

#[test]
fn events_follow_the_story() {
    let fake = small();
    let mut log = EventLog::new();
    for frame in frames(&fake) {
        log.observe(&frame);
    }
    for alert in &fake.alerts {
        log.alert(alert);
    }
    let all = events(&log);
    let find = |kind: EventKind, text: &str| {
        all.iter()
            .find(|e| e.kind == kind && e.label.contains(text))
            .map(|e| e.at_ms)
    };
    assert!(near(
        find(EventKind::ListenOpen, "5173").expect("open"),
        &fake,
        305,
        6
    ));
    assert!(near(
        find(EventKind::ListenClose, "5173").expect("close"),
        &fake,
        60,
        2
    ));
    assert!(near(
        find(EventKind::SessionStart, "node.exe").expect("start"),
        &fake,
        305,
        6
    ));
    assert!(find(EventKind::SessionEnd, "node.exe").is_some());
    let churn: u32 = all
        .iter()
        .filter(|e| e.kind == EventKind::Churn)
        .map(|e| u32::from(e.count))
        .sum();
    assert!(churn > 40, "the build burst shows as churn");
    let alert = all
        .iter()
        .find(|e| e.kind == EventKind::Alert(Level::Medium))
        .expect("alert");
    assert!(near(alert.at_ms, &fake, 134, 1));
}

#[test]
fn the_same_alert_within_a_minute_bumps_the_count() {
    let mut log = EventLog::new();
    let now = SystemTime::now();
    let note = |at| AlertNote {
        at,
        id: 7,
        level: Level::High,
        title: "x".into(),
    };
    log.alert(&note(now));
    log.alert(&note(now + Duration::from_secs(30)));
    log.alert(&note(now + Duration::from_secs(300)));
    let all = events(&log);
    assert_eq!(all.len(), 2);
    assert_eq!(all[0].count, 2);
}

#[test]
fn lifetimes_answer_presence_for_ghost_rows() {
    let fake = small();
    let mut lives = Lifetimes::default();
    for frame in frames(&fake) {
        lives.observe(&frame);
    }
    let vite = fake.samples.iter().rev().find_map(|s| {
        (s.snapshot.processes.iter()).find(|p| p.command.iter().any(|c| c.contains("vite.js")))
    });
    let subject = Subject::Process(vite.expect("vite").key);
    assert!(matches!(
        lives.presence(&subject, fake.ago(400)),
        Presence::NotYet { .. }
    ));
    assert_eq!(lives.presence(&subject, fake.ago(200)), Presence::Present);
    assert!(matches!(
        lives.presence(&subject, fake.ago(10)),
        Presence::Gone { .. }
    ));
    let unknown = Subject::Process(sweeploom_core::ProcessKey::new(1, None));
    assert_eq!(lives.presence(&unknown, fake.now), Presence::Unknown);
}
