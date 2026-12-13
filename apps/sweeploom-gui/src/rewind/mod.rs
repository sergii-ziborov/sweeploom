//! The rewind timeline in the app: one in-memory history of everything the
//! live views draw, owned by a worker thread (`sweeploom-rewind`).
//!
//! The seam is a display swap. `app.snapshot`, `app.sessions` and
//! `app.net.flows` always hold what the timeline screens draw. While rewound
//! the live values wait in a stash, and every live writer runs inside
//! `app.with_live(..)`. Decisions (in use, plans, stop targets, jobs) read
//! live state through [`live()`] and never the shown moment.

// The read API and the transitions are consumed by packages R2, R3a and R3b;
// until they land, only the tests call parts of them.
#![allow(dead_code)]

use std::collections::HashMap;
use std::sync::atomic::{AtomicUsize, Ordering};
use std::time::{Instant, SystemTime};

use eframe::egui;
use sweeploom_core::ProcessKey;
use sweeploom_process::ProcessSnapshotSet;
use sweeploom_rewind::{Config, Handle, HostAt, ProcTail, RecordKind, Tail, Tap};

use crate::app::SweepLoomApp;
use crate::netview::FlowHistory;
use crate::prefs_rewind::RewindPrefs;
use crate::watch::SampleKind;

mod bar;
mod clock;
mod feed;
mod ghost;
#[cfg(debug_assertions)]
mod inject;
mod keys;
mod live;
mod lock;
mod read;
mod seam;
mod transitions;

#[cfg(test)]
mod clock_tests;
#[cfg(test)]
mod feed_tests;
#[cfg(test)]
mod live_tests;
#[cfg(test)]
mod scan_tests;
#[cfg(test)]
mod seam_more_tests;
#[cfg(test)]
mod seam_tests;
#[cfg(test)]
mod tray_tests;

// The read API and the contracts are used by packages R2, R3a and R3b.
pub(crate) use bar::bar;
#[allow(unused_imports)]
pub(crate) use clock::{ago, hms, minus};
pub(crate) use feed::after_sample;
#[allow(unused_imports)]
pub(crate) use ghost::{GhostAct, ghost_row};
#[cfg(debug_assertions)]
pub(crate) use inject::inject_fake;
pub(crate) use keys::keys;
#[allow(unused_imports)]
pub(crate) use live::{LiveRef, live, live_process, live_processes, live_session};
#[cfg(test)]
pub(crate) use lock::{Power, on_power};
#[allow(unused_imports)]
pub(crate) use lock::{poll_power, subscribe_power};
#[allow(unused_imports)]
pub(crate) use read::*;
pub(crate) use seam::Stash;
#[allow(unused_imports)]
pub(crate) use transitions::{
    clear, guard_present, on_hidden, on_shown, pause, resume, seek, step, step_secs,
};

/// Height of the timeline bar. It replaces the page's 20-px top margin.
pub(crate) const BAR_H: f32 = 24.0;
/// Gap between the bar and the page.
pub(crate) const BAR_GAP: f32 = 4.0;

/// Rewound apps in this process. Background jobs that spawn processes check it.
static HELD: AtomicUsize = AtomicUsize::new(0);

/// True while any timeline is rewound: nothing may spawn a process because of
/// what a past moment shows.
pub(crate) fn spawns_held() -> bool {
    HELD.load(Ordering::Relaxed) > 0
}

/// Live, or paused at a moment.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(crate) enum Mode {
    /// The screens show now.
    Live,
    /// The screens show a past moment.
    Paused {
        /// Where the user put the cursor (the shown time once it arrives).
        at: SystemTime,
        /// Time of the frame on screen.
        shown_at: SystemTime,
        /// When the pause began.
        since: Instant,
    },
}

/// What the shown moment carries beyond the three swapped fields.
#[derive(Default)]
pub(crate) struct Shown {
    pub(super) host: HostAt,
    pub(super) tail: Option<Tail>,
    pub(super) procs: HashMap<ProcessKey, ProcTail>,
    pub(super) kind: Option<RecordKind>,
    /// Core history as it was when paused, until the first moment arrives.
    pub(super) cores: Option<crate::widgets::cpu_cores::CoreHistory>,
}

/// The sampler thread's end of the timeline: offers finished samples.
#[derive(Clone)]
pub(crate) struct Offer {
    tap: Tap,
    keep_tray: bool,
}

impl Offer {
    /// Offer a finished sample. Full and Watch-only samples are recorded; a
    /// tray sample only with In the tray = Keep. Never blocks.
    pub(crate) fn send(&self, snapshot: &ProcessSnapshotSet, kind: SampleKind) {
        match kind {
            SampleKind::Full => self.tap.offer(snapshot, RecordKind::Full),
            SampleKind::WatchOnly => self.tap.offer(snapshot, RecordKind::Light),
            SampleKind::Background if self.keep_tray => {
                self.tap.offer_with(snapshot, RecordKind::Light, true)
            }
            SampleKind::Background => false,
        };
    }
}

/// Everything the app holds of the timeline.
pub(crate) struct Rewind {
    pub(super) handle: Option<Handle<FlowHistory>>,
    pub(super) mode: Mode,
    /// Bumped by every transition; a Moment of another value is trashed unseen.
    pub(super) seq: u64,
    pub(super) stash: Option<Stash>,
    /// Inside `with_live`: the fields hold live state, transitions wait.
    pub(super) in_live: bool,
    pub(super) queued: Vec<transitions::Transition>,
    pub(super) shown: Shown,
    /// A Materialize is in flight since then: poll again soon.
    pub(super) waiting: Option<Instant>,
    pub(super) applied: Option<(bool, Config)>,
    pub(super) inert: bool,
    pub(super) fake: bool,
    pub(super) beat: clock::Heartbeat,
    power: lock::PowerState,
    pub(super) feed: feed::Feed,
}

impl Rewind {
    fn base(inert: bool) -> Self {
        Self {
            handle: None,
            mode: Mode::Live,
            seq: 0,
            stash: None,
            in_live: false,
            queued: Vec::new(),
            shown: Shown::default(),
            waiting: None,
            applied: None,
            inert,
            fake: false,
            beat: clock::Heartbeat::default(),
            power: lock::PowerState::default(),
            feed: feed::Feed::new(),
        }
    }

    /// A timeline that records once the first sample is offered.
    pub(crate) fn new(_prefs: &RewindPrefs) -> Self {
        Self::base(false)
    }

    /// Never records, never spawns a thread. Tests and layout tests.
    #[cfg(test)]
    pub(crate) fn inert() -> Self {
        Self::base(true)
    }

    /// Inline mode: the worker runs on the caller in `frame`. No thread.
    #[cfg(debug_assertions)]
    pub(crate) fn fake(handle: Handle<FlowHistory>) -> Self {
        let mut rewind = Self::base(false);
        rewind.handle = Some(handle);
        rewind.fake = true;
        rewind
    }

    /// True for tests that never record.
    pub(crate) fn is_inert(&self) -> bool {
        self.inert
    }

    /// True while the screens show a past moment.
    pub(crate) fn is_rewound(&self) -> bool {
        matches!(self.mode, Mode::Paused { .. })
    }

    /// True while a made-up timeline stands in for live samples.
    pub(crate) fn is_fake(&self) -> bool {
        self.fake
    }

    /// The stash, when it holds the live state (rewound, outside `with_live`).
    pub(super) fn stash(&self) -> Option<&Stash> {
        if self.in_live {
            None
        } else {
            self.stash.as_ref()
        }
    }

    /// The offer for the sampler thread. Starts the worker on first use when
    /// recording is on and the window is visible.
    pub(crate) fn tap(&mut self, prefs: &RewindPrefs, visible: bool) -> Offer {
        let keep_tray = prefs.tray == crate::prefs_rewind::TrayMode::Keep;
        let off = Offer {
            tap: Tap::off(),
            keep_tray,
        };
        if self.inert || self.fake || self.power.blocked() || !prefs.enabled {
            return off;
        }
        if self.handle.is_none() && visible {
            self.handle = Some(Handle::spawn(
                transitions::config_of(prefs),
                crate::netview::FlowReplay::default(),
            ));
            self.applied = Some((true, transitions::config_of(prefs)));
        }
        self.handle.as_ref().map_or(off, |handle| Offer {
            tap: handle.tap(),
            keep_tray,
        })
    }

    /// Stop the worker thread (quit). Waits up to a second.
    pub(crate) fn stop(&mut self) {
        if let Some(handle) = &mut self.handle {
            handle.stop();
        }
        self.handle = None;
    }

    /// Hand a value to the worker to free, so the UI thread never does.
    pub(super) fn trash(&self, value: Box<dyn std::any::Any + Send>) {
        if let Some(handle) = &self.handle {
            handle.send(sweeploom_rewind::Control::Trash(value));
        }
    }
}

#[cfg(test)]
impl SweepLoomApp {
    /// The stash that holds the live state while rewound, for tests that change it.
    pub(crate) fn rewind_stash_for_tests(&mut self) -> Option<&mut Stash> {
        self.rewind.stash.as_mut()
    }
}

impl Drop for Rewind {
    fn drop(&mut self) {
        if self.is_rewound() {
            HELD.fetch_sub(1, Ordering::Relaxed);
        }
    }
}

/// Per-frame work: settings, the worker's answers and the repaint clock.
/// Runs right after `refresh_live`.
pub(crate) fn frame(app: &mut SweepLoomApp, ctx: &egui::Context) {
    seam::frame(app, ctx);
}

/// The modal screens that eat Left, Right and Space before the timeline does.
pub(crate) fn keys_blocked(app: &SweepLoomApp, ctx: &egui::Context) -> bool {
    app.inspect.is_open()
        || crate::netview::node_open(app)
        || app.disk_actions.dialog_open()
        || app.native_cleanup.dialog_open()
        || egui::Popup::is_any_open(ctx)
        || ctx.wants_keyboard_input()
        || !bar_visible(app)
}
