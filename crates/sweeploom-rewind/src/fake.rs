//! A deterministic made-up machine and its story, for tests and shots.
//!
//! Times are seconds before `now`. The story: no samples from -9:20 to -8:40,
//! a cargo build burst at -7:30, a vite dev server (port 5173) from -5:05 to
//! -1:00, `npm` opening 12 connections to registry.npmjs.org at -3:40 and a
//! Medium alert at -2:14.

use std::sync::Arc;
use std::time::{Duration, SystemTime};

use crate::fake_story::{Role, noise, story};
use crate::fake_world::snapshot_at;
use crate::{AlertNote, Handle, HostAt, HostNote, Level, Note, RecordKind, Sample};

/// Size and span of the made-up timeline.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct FakeShape {
    /// Steady background processes.
    pub procs: usize,
    /// Steady flows (a fifth are listeners).
    pub flows: usize,
    /// Minutes of history.
    pub minutes: u64,
    /// Seconds between frames in the newest two minutes.
    pub step_s: u64,
}

impl Default for FakeShape {
    fn default() -> Self {
        Self {
            procs: 160,
            flows: 90,
            minutes: 10,
            step_s: 1,
        }
    }
}

/// Samples and notes in recording order.
pub struct FakeTimeline {
    /// The newest frame's time.
    pub now: SystemTime,
    /// One sample per frame, oldest first.
    pub samples: Vec<Sample>,
    /// Host meters per frame.
    pub hosts: Vec<HostNote>,
    /// Alerts of the story.
    pub alerts: Vec<AlertNote>,
}

impl FakeTimeline {
    /// Build the timeline ending at `now`: 5-s frames, 1-s (`step_s`) frames in
    /// the newest two minutes, and the hole of the story.
    #[must_use]
    pub fn demo(now: SystemTime, shape: FakeShape) -> Self {
        let story = story();
        let mut out = Self {
            now,
            samples: Vec::new(),
            hosts: Vec::new(),
            alerts: vec![AlertNote {
                at: now - Duration::from_secs(134),
                id: 1,
                level: Level::Medium,
                title: Arc::from("powershell.exe ran a command line with encoded command"),
            }],
        };
        let mut off = -((shape.minutes * 60) as i64);
        while off <= 0 {
            if !(-555..=-525).contains(&off) {
                out.push(now, off, &shape, &story);
            }
            off += if off < -120 {
                5
            } else {
                shape.step_s.max(1) as i64
            };
        }
        out
    }

    fn push(&mut self, now: SystemTime, off: i64, shape: &FakeShape, story: &[Role]) {
        let snapshot = snapshot_at(now, off, shape, story);
        let t = off.unsigned_abs();
        let npm = (-220..-160).contains(&off);
        let rate = if npm { 4_000_000.0 } else { 150_000.0 } * (0.6 + noise(t, 3));
        self.hosts.push(HostNote {
            at: snapshot.captured_at,
            host: HostAt {
                rx_bps: Some(rate),
                tx_bps: Some(rate * 0.12),
                gpu_pct: Some(3.0 + noise(t, 4) * 6.0),
            },
        });
        self.samples.push(Sample {
            snapshot,
            kind: RecordKind::Full,
            hidden: false,
            born: 0,
        });
    }

    /// The time `secs` seconds before the newest frame.
    #[must_use]
    pub fn ago(&self, secs: u64) -> SystemTime {
        self.now - Duration::from_secs(secs)
    }

    /// Record everything through an inline handle. Alerts and host meters are
    /// delivered in time order, as the live feed would.
    pub fn feed<N: Send + 'static>(&self, handle: &mut Handle<N>) {
        let tap = handle.tap();
        let mut alerts = self.alerts.iter().peekable();
        for (sample, host) in self.samples.iter().zip(&self.hosts) {
            let at = sample.snapshot.captured_at;
            while let Some(alert) = alerts.next_if(|alert| alert.at <= at) {
                handle.note(Note::Alert(alert.clone()));
            }
            tap.offer(&sample.snapshot, sample.kind);
            handle.note(Note::Host(*host));
            handle.pump();
        }
        handle.pump();
    }
}
