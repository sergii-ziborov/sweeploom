//! Moving between live and a past moment. Every transition bumps `seq`.
//!
//! Transitions run on the UI thread and never wait on the worker. Inside
//! `with_live` they are queued and applied on exit, because the fields hold
//! live state there.

use std::mem::replace;
use std::time::{Duration, Instant, SystemTime};

use sweeploom_rewind::{ClearReason, Config, Control, Snap};

use super::seam::Stash;
use super::{HELD, Mode, Shown};
use crate::app::SweepLoomApp;
use crate::prefs_rewind::{RewindPrefs, TrayMode};

/// What can be asked of the timeline.
#[derive(Clone, Copy)]
pub(crate) enum Transition {
    Pause,
    Seek(SystemTime, Snap),
    Resume,
    Clear(ClearReason),
}

/// Worker settings for the prefs.
pub(super) fn config_of(prefs: &RewindPrefs) -> Config {
    Config {
        cap_bytes: prefs.bytes(),
        ..Config::new(prefs.duration().as_secs(), 32)
    }
}

/// Apply now, or queue while inside `with_live`.
pub(super) fn request(app: &mut SweepLoomApp, transition: Transition) {
    if app.rewind.in_live {
        app.rewind.queued.push(transition);
    } else {
        apply(app, transition);
    }
}

pub(super) fn apply(app: &mut SweepLoomApp, transition: Transition) {
    match transition {
        Transition::Pause => pause_now(app),
        Transition::Seek(at, snap) => seek_now(app, at, snap),
        Transition::Resume => resume_now(app),
        Transition::Clear(reason) => clear_now(app, reason),
    }
}

fn hold(app: &mut SweepLoomApp, held: bool) {
    app.node_versions.hold = held;
}

/// Freeze the screens at the newest sample. The live state is cloned into the
/// stash once; the originals stay on screen.
fn pause_now(app: &mut SweepLoomApp) {
    if app.rewind.is_rewound() {
        return;
    }
    app.rewind.seq += 1;
    let at = app
        .snapshot
        .as_ref()
        .map_or_else(SystemTime::now, |snapshot| snapshot.captured_at);
    app.rewind.stash = Some(Stash {
        snapshot: app.snapshot.clone(),
        sessions: app.sessions.clone(),
        flows: app.net.flows.clone(),
    });
    app.rewind.shown = Shown {
        host: app.rewind.feed.last_host(),
        ..Shown::default()
    };
    app.rewind.mode = Mode::Paused {
        at,
        shown_at: at,
        since: Instant::now(),
    };
    HELD.fetch_add(1, std::sync::atomic::Ordering::Relaxed);
    hold(app, true);
}

fn seek_now(app: &mut SweepLoomApp, at: SystemTime, snap: Snap) {
    pause_now(app);
    app.rewind.seq += 1;
    if let Mode::Paused { at: cursor, .. } = &mut app.rewind.mode {
        *cursor = at;
    }
    let seq = app.rewind.seq;
    if let Some(handle) = &app.rewind.handle {
        handle.send(Control::Materialize { seq, at, snap });
        app.rewind.waiting = Some(Instant::now());
    }
}

/// Back to live: the stash returns to the fields and the shown moment goes to
/// the worker to free.
fn resume_now(app: &mut SweepLoomApp) {
    if !app.rewind.is_rewound() {
        return;
    }
    app.rewind.seq += 1;
    if let Some(stash) = app.rewind.stash.take() {
        let shown = (
            replace(&mut app.snapshot, stash.snapshot),
            replace(&mut app.sessions, stash.sessions),
            replace(&mut app.net.flows, stash.flows),
        );
        app.rewind.trash(Box::new(shown));
    }
    app.rewind.mode = Mode::Live;
    app.rewind.shown = Shown::default();
    app.rewind.waiting = None;
    HELD.fetch_sub(1, std::sync::atomic::Ordering::Relaxed);
    hold(app, false);
}

fn clear_now(app: &mut SweepLoomApp, reason: ClearReason) {
    resume_now(app);
    if let Some(handle) = &app.rewind.handle {
        handle.send(Control::Clear(reason));
    }
    app.rewind.feed.reset();
    // Hiding to the tray trims memory itself.
    if reason != ClearReason::Hidden && !cfg!(test) {
        sweeploom_autofill::trim_memory();
    }
}

/// Leave Live at the newest sample.
pub(crate) fn pause(app: &mut SweepLoomApp) {
    request(app, Transition::Pause);
}

/// Show the newest frame at or before `at`. Pauses first when live.
pub(crate) fn seek(app: &mut SweepLoomApp, at: SystemTime) {
    request(app, Transition::Seek(at, Snap::AtOrBefore));
}

/// Back to live.
pub(crate) fn resume(app: &mut SweepLoomApp) {
    request(app, Transition::Resume);
}

/// Drop the whole timeline. Resumes first.
pub(crate) fn clear(app: &mut SweepLoomApp, reason: ClearReason) {
    request(app, Transition::Clear(reason));
}

/// One frame back (`dir` < 0) or forward. Left from live pauses first; Right
/// at the newest frame does nothing and never resumes by itself.
pub(crate) fn step(app: &mut SweepLoomApp, dir: i32) {
    if dir == 0 || (dir > 0 && !app.rewind.is_rewound()) {
        return;
    }
    pause(app);
    if super::out_of_window(app) {
        // Older than anything kept: forward goes to the oldest frame, back does nothing.
        if dir > 0
            && let Some(oldest) = super::oldest(app)
        {
            seek(app, oldest);
        }
        return;
    }
    let base = super::cursor(app).unwrap_or_else(SystemTime::now);
    let snap = if dir < 0 { Snap::Before } else { Snap::After };
    request(app, Transition::Seek(base, snap));
}

/// Move the cursor `secs` seconds (negative: back). Pauses first when live.
pub(crate) fn step_secs(app: &mut SweepLoomApp, secs: i64) {
    if secs == 0 || (secs > 0 && !app.rewind.is_rewound()) {
        return;
    }
    pause(app);
    if secs < 0 && super::out_of_window(app) {
        return;
    }
    let base = super::cursor(app).unwrap_or_else(SystemTime::now);
    let span = Duration::from_secs(secs.unsigned_abs());
    let target = if secs < 0 {
        base.checked_sub(span).unwrap_or(SystemTime::UNIX_EPOCH)
    } else {
        base + span
    };
    seek(app, target);
}

/// Stop, Terminate and the other execution chokepoints call this first. While
/// rewound it goes back to live, says so, and refuses. Inside `with_live`
/// the fields hold live state, so it passes.
pub(crate) fn guard_present(app: &mut SweepLoomApp) -> bool {
    if app.rewind.in_live || !app.rewind.is_rewound() {
        return true;
    }
    resume(app);
    app.action_message = Some("Back to live. Check the process and confirm again.".to_owned());
    false
}

/// The window is hiding to the tray. A paused timeline returns to live. With
/// In the tray = Clear everything recorded goes; with Keep it stays, and
/// Watch's light samples keep being recorded.
pub(crate) fn on_hidden(app: &mut SweepLoomApp) {
    resume(app);
    app.rewind.beat.reset();
    if app.prefs.rewind.tray == TrayMode::Clear {
        clear(app, ClearReason::Hidden);
    } else if let Some(handle) = &app.rewind.handle {
        handle.send(Control::Tray {
            at: SystemTime::now(),
            hidden: true,
        });
    }
}

/// The window is back. The stall clock starts over, so the hidden span is
/// never mistaken for a sleep.
pub(crate) fn on_shown(app: &mut SweepLoomApp) {
    app.rewind.beat.reset();
    if app.prefs.rewind.tray == TrayMode::Keep
        && let Some(handle) = &app.rewind.handle
    {
        handle.send(Control::Tray {
            at: SystemTime::now(),
            hidden: false,
        });
    }
}

/// Tell the worker about changed prefs. Off clears and stops it.
pub(super) fn sync_config(app: &mut SweepLoomApp) {
    let want = (app.prefs.rewind.enabled, config_of(&app.prefs.rewind));
    if app.rewind.applied == Some(want) || app.rewind.fake || app.rewind.inert {
        return;
    }
    if !want.0 {
        clear(app, ClearReason::Off);
        // The UI never waits on the worker: it stops once its channels close.
        // Only quitting joins it (`Rewind::stop`).
        if let Some(handle) = app.rewind.handle.take() {
            handle.send(Control::Stop);
        }
    } else if let Some(handle) = &app.rewind.handle {
        handle.send(Control::Configure(want.1));
    }
    app.rewind.applied = Some(want);
}
