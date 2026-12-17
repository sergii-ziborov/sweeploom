//! The display swap: `with_live`, installing a moment, and the per-frame work.

use std::mem::{replace, swap};
use std::time::{Duration, SystemTime};

use eframe::egui;
use sweeploom_core::LiveSession;
use sweeploom_process::ProcessSnapshotSet;
use sweeploom_rewind::{ClearReason, Moment};

use super::transitions::{self, Transition, apply, request};
use super::{Mode, Shown};
use crate::app::SweepLoomApp;
use crate::netview::FlowHistory;

/// The live state while the screens show a past moment.
pub(crate) struct Stash {
    pub(crate) snapshot: Option<ProcessSnapshotSet>,
    pub(crate) sessions: Vec<LiveSession>,
    pub(crate) flows: FlowHistory,
}

/// Exchange the three displayed fields with the stash.
fn swap_fields(app: &mut SweepLoomApp) {
    if let Some(stash) = app.rewind.stash.as_mut() {
        swap(&mut app.snapshot, &mut stash.snapshot);
        swap(&mut app.sessions, &mut stash.sessions);
        swap(&mut app.net.flows, &mut stash.flows);
    }
}

impl SweepLoomApp {
    /// Run `f` with the live state in `snapshot`, `sessions` and `net.flows`.
    /// Live: just runs `f`. Rewound: swaps the stash in, runs `f`, swaps the
    /// shown moment back. Mode changes asked for inside `f` (resume, pause,
    /// seek, clear) wait and are applied on exit. Nested calls just run `f`.
    pub(crate) fn with_live<R>(&mut self, f: impl FnOnce(&mut Self) -> R) -> R {
        if self.rewind.in_live {
            return f(self);
        }
        self.rewind.in_live = true;
        let swapped = self.rewind.is_rewound();
        if swapped {
            swap_fields(self);
        }
        let out = f(self);
        if swapped {
            swap_fields(self);
        }
        self.rewind.in_live = false;
        for transition in std::mem::take(&mut self.rewind.queued) {
            apply(self, transition);
        }
        out
    }
}

/// Show `moment`, trashing what it replaces. A moment of another request, or
/// one that arrives after Back to live, is trashed unseen.
fn install(app: &mut SweepLoomApp, moment: Moment<FlowHistory>) {
    let Mode::Paused { since, .. } = app.rewind.mode else {
        app.rewind.trash(Box::new(moment));
        return;
    };
    let old = (
        app.snapshot.replace(moment.snapshot),
        replace(&mut app.sessions, moment.sessions),
        replace(&mut app.net.flows, moment.net),
    );
    app.rewind.trash(Box::new(old));
    app.rewind.shown = Shown {
        host: moment.host,
        tail: Some(moment.tail),
        procs: moment.procs,
        kind: Some(moment.kind),
        cores: None,
    };
    app.rewind.waiting = None;
    app.rewind.mode = Mode::Paused {
        at: moment.at,
        shown_at: moment.at,
        since,
    };
}

/// Take the worker's answers. At most the newest matching moment is shown.
fn take_moments(app: &mut SweepLoomApp) {
    let mut arrived = Vec::new();
    if let Some(handle) = &app.rewind.handle {
        while let Some(moment) = handle.poll() {
            arrived.push(moment);
        }
    }
    let mut newest: Option<Moment<FlowHistory>> = None;
    for moment in arrived {
        if moment.seq == app.rewind.seq && app.rewind.is_rewound() {
            if let Some(older) = newest.replace(moment) {
                app.rewind.trash(Box::new(older));
            }
        } else {
            app.rewind.trash(Box::new(moment));
        }
    }
    if let Some(moment) = newest {
        install(app, moment);
    }
}

/// How long to poll at 60 fps for a moment before settling to the slow clock.
/// The worker sends no answer when there is nothing to show (an empty
/// timeline, a store swap), so a request must not keep the UI repainting.
const ANSWER_POLL: Duration = Duration::from_secs(2);

fn stop_waiting_if_unanswerable(app: &mut SweepLoomApp) {
    let Some(since) = app.rewind.waiting else {
        return;
    };
    let empty = app.rewind.handle.as_ref().is_some_and(|handle| {
        handle
            .shared()
            .try_lock()
            .is_ok_and(|shared| shared.newest.is_none())
    });
    if empty || since.elapsed() > ANSWER_POLL {
        app.rewind.waiting = None;
    }
}

/// Settings, the worker's answers and the repaint clock. Runs right after
/// `refresh_live`, outside `with_live`.
pub(super) fn frame(app: &mut SweepLoomApp, ctx: &egui::Context) {
    transitions::sync_config(app);
    // A minimized window draws few frames, so its silence alone says nothing
    // about sleep. Next to such a frame only wall-clock time the monotonic
    // clock missed counts (a suspend). A gap between frames of a window that
    // was up is a stall as before, and `lock::on_power` clears on Suspend.
    let minimized = ctx.input(|input| input.viewport().minimized) == Some(true);
    if app.rewind.beat.beat_at(
        SystemTime::now(),
        std::time::Instant::now(),
        minimized || app.hidden,
    ) {
        request(app, Transition::Clear(ClearReason::Sleep));
    }
    if let Some(handle) = app.rewind.handle.as_mut() {
        handle.pump();
    }
    take_moments(app);
    // Paused at now: the cores card must stop with the rest, though the live
    // history keeps growing, until the first moment brings its own series.
    let shown = &mut app.rewind.shown;
    if app.rewind.mode != Mode::Live && shown.tail.is_none() && shown.cores.is_none() {
        shown.cores = Some(crate::widgets::cpu_cores::history(ctx));
    }
    let failed = app.rewind.handle.as_ref().is_some_and(|handle| {
        handle
            .shared()
            .try_lock()
            .is_ok_and(|shared| shared.error.is_some())
    });
    if failed && app.rewind.is_rewound() {
        request(app, Transition::Resume);
    }
    stop_waiting_if_unanswerable(app);
    if app.rewind.waiting.is_some() {
        ctx.request_repaint_after(Duration::from_millis(16));
    } else if app.rewind.is_rewound() {
        ctx.request_repaint_after(Duration::from_secs(1));
    }
}
