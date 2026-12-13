//! The worker through its handle, inline and on a thread.

use std::time::{Duration, Instant, SystemTime};

use sweeploom_core::{SessionActivity, SessionId};
use sweeploom_session::{AttributionRoots, sessions_from_snapshot};

use crate::{
    Config, Control, Event, FakeShape, FakeTimeline, FlowId, FlowStamp, Handle, Moment, NetReplay,
    NetSource, Note, RecordKind, ScoreNote, SessionScore, Snap, Stats,
};

#[derive(Default)]
pub(crate) struct Count {
    steps: usize,
    last: Option<SystemTime>,
}

impl NetReplay for Count {
    type Out = (usize, Option<SystemTime>);
    fn start(&mut self) {
        *self = Self::default();
    }
    fn step(&mut self, at: SystemTime, procs: &mut dyn Iterator<Item = NetSource<'_>>) {
        assert!(procs.next().is_some());
        self.steps += 1;
        self.last = Some(at);
    }
    fn finish(&mut self, _: &dyn Fn(&FlowId) -> Option<FlowStamp>) -> Self::Out {
        (self.steps, self.last)
    }
}

pub(crate) type H = Handle<(usize, Option<SystemTime>)>;

pub(crate) fn small() -> FakeTimeline {
    let shape = FakeShape {
        procs: 24,
        flows: 10,
        ..FakeShape::default()
    };
    FakeTimeline::demo(SystemTime::now(), shape)
}

pub(crate) fn handle() -> H {
    Handle::inline(Config::new(600, 64), Count::default())
}

pub(crate) fn fed(fake: &FakeTimeline) -> H {
    let mut h = handle();
    fake.feed(&mut h);
    h
}

pub(crate) fn ask(h: &mut H, at: SystemTime, snap: Snap) -> Moment<(usize, Option<SystemTime>)> {
    h.send(Control::Materialize { seq: 1, at, snap });
    h.pump();
    h.poll().expect("a moment")
}

pub(crate) fn events_of(h: &H) -> Vec<Event> {
    let shared = h.shared();
    let shared = shared.lock().expect("shared");
    shared
        .events
        .iter()
        .flat_map(|c| c.iter().cloned())
        .collect()
}

pub(crate) fn stats_of(h: &H) -> Stats {
    h.shared().lock().expect("shared").stats
}

fn session_of(snapshot: &sweeploom_process::ProcessSnapshotSet) -> SessionId {
    let mut grouped = snapshot.clone();
    sessions_from_snapshot(&mut grouped, &AttributionRoots::default())[0].id
}

#[test]
fn inline_runs_are_deterministic() {
    let fake = small();
    let (mut a, mut b) = (fed(&fake), fed(&fake));
    let (sa, sb) = (stats_of(&a), stats_of(&b));
    assert_eq!(sa.frames, fake.samples.len());
    assert_eq!((sa.frames, sa.keyframes), (sb.frames, sb.keyframes));
    assert_eq!(events_of(&a).len(), events_of(&b).len());
    assert_eq!(sa.late_notes, 0);
    let at = fake.ago(150);
    let (ma, mb) = (
        ask(&mut a, at, Snap::AtOrBefore),
        ask(&mut b, at, Snap::AtOrBefore),
    );
    assert!(ma.snapshot.processes == mb.snapshot.processes);
    assert_eq!(ma.net, mb.net);
}

#[test]
fn offering_never_blocks_and_counts_what_it_drops() {
    let mut h = handle();
    let tap = h.tap();
    let fake = small();
    let snapshot = fake.samples[0].snapshot.clone();
    for sample in &fake.samples[..4] {
        assert!(tap.offer(&sample.snapshot, RecordKind::Full));
    }
    let started = Instant::now();
    for _ in 0..1000 {
        assert!(!tap.offer(&snapshot, RecordKind::Full));
    }
    assert!(started.elapsed() < Duration::from_millis(50));
    assert_eq!(tap.dropped(), 1000);
    h.pump();
    assert_eq!(stats_of(&h).dropped, 1000);
    assert_eq!(stats_of(&h).frames, 4);
    assert!(!crate::Tap::off().offer(&snapshot, RecordKind::Full));
}

#[test]
fn stop_joins_the_thread_in_under_a_second() {
    let mut h = H::spawn(Config::default(), Count::default());
    let tap = h.tap();
    let fake = small();
    tap.offer(&fake.samples[0].snapshot, RecordKind::Full);
    let deadline = Instant::now() + Duration::from_secs(5);
    while stats_of(&h).frames == 0 && Instant::now() < deadline {
        std::thread::sleep(Duration::from_millis(10));
    }
    assert_eq!(stats_of(&h).frames, 1);
    let started = Instant::now();
    h.stop();
    assert!(started.elapsed() < Duration::from_secs(1));
}

#[test]
fn a_panic_sets_the_error_and_restart_recovers() {
    let mut h = handle();
    let tap = h.tap();
    let fake = small();
    tap.offer(&fake.samples[0].snapshot, RecordKind::Full);
    h.pump();
    h.send(Control::Panic);
    h.pump();
    {
        let shared = h.shared();
        let shared = shared.lock().expect("shared");
        assert_eq!(shared.error.as_deref(), Some(crate::worker::ERROR_TEXT));
        assert_eq!(shared.stats.frames, 0);
    }
    tap.offer(&fake.samples[1].snapshot, RecordKind::Full);
    h.pump();
    assert_eq!(stats_of(&h).frames, 0, "samples are dropped while failed");
    h.send(Control::Restart);
    h.pump();
    tap.offer(&fake.samples[1].snapshot, RecordKind::Full);
    h.pump();
    assert!(h.shared().lock().expect("shared").error.is_none());
    assert_eq!(stats_of(&h).frames, 1);
}

fn override_for(id: SessionId, at: SystemTime) -> ScoreNote {
    ScoreNote {
        at,
        scores: vec![SessionScore {
            id,
            activity: SessionActivity::SleepingMemoryHeavy,
            recommendation: sweeploom_core::SessionRecommendation {
                recommendation: sweeploom_core::Recommendation::Recommended,
                estimated_reclaimable_rss: 7,
            },
            last_activity: None,
        }],
    }
}

fn activity(moment: &Moment<(usize, Option<SystemTime>)>, id: SessionId) -> SessionActivity {
    moment
        .sessions
        .iter()
        .find(|s| s.id == id)
        .expect("session")
        .activity
}

#[test]
fn a_score_note_overrides_only_its_frame_and_light_frames_carry_it() {
    let fake = small();
    let (a, b) = (
        &fake.samples[fake.samples.len() - 2],
        fake.samples.last().expect("sample"),
    );
    let id = session_of(&b.snapshot);
    let mut h = handle();
    let tap = h.tap();
    tap.offer(&a.snapshot, RecordKind::Full);
    h.pump();
    tap.offer(&b.snapshot, RecordKind::Full);
    h.note(Note::Score(override_for(id, b.snapshot.captured_at)));
    h.pump();
    let mut light = b.snapshot.clone();
    light.captured_at += Duration::from_secs(3);
    tap.offer(&light, RecordKind::Light);
    h.pump();
    let wanted = SessionActivity::SleepingMemoryHeavy;
    let at_b = ask(&mut h, b.snapshot.captured_at, Snap::AtOrBefore);
    assert_eq!(activity(&at_b, id), wanted);
    let at_a = ask(&mut h, a.snapshot.captured_at, Snap::AtOrBefore);
    assert_ne!(
        at_a.sessions
            .iter()
            .find(|s| s.id == id)
            .map(|s| s.activity),
        Some(wanted)
    );
    let at_light = ask(&mut h, light.captured_at, Snap::AtOrBefore);
    assert_eq!(at_light.kind, RecordKind::Light);
    assert_eq!(activity(&at_light, id), wanted);
}

#[test]
fn a_note_reaches_its_frame_even_when_the_next_sample_is_already_queued() {
    let fake = small();
    let n = fake.samples.len();
    let (first, this, next) = (
        &fake.samples[n - 3],
        &fake.samples[n - 2],
        &fake.samples[n - 1],
    );
    let id = session_of(&this.snapshot);
    let mut h = handle();
    let tap = h.tap();
    tap.offer(&first.snapshot, RecordKind::Full);
    h.pump();
    // The worker is "paused": sample N, note N and sample N+1 all wait.
    tap.offer(&this.snapshot, RecordKind::Full);
    h.note(Note::Score(override_for(id, this.snapshot.captured_at)));
    tap.offer(&next.snapshot, RecordKind::Full);
    h.pump();
    let moment = ask(&mut h, this.snapshot.captured_at, Snap::AtOrBefore);
    assert_eq!(activity(&moment, id), SessionActivity::SleepingMemoryHeavy);
    assert_eq!(stats_of(&h).late_notes, 0);
    // A note for a frame that was sealed long ago is late.
    h.note(Note::Score(override_for(id, first.snapshot.captured_at)));
    h.pump();
    assert_eq!(stats_of(&h).late_notes, 1);
}
