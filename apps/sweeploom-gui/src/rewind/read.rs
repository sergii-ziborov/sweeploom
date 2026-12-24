//! What the views may ask the timeline: the shown time and the extras that
//! travel with a moment (host meters, series, per-process tails).

use std::time::{Duration, SystemTime};

use eframe::egui;
use sweeploom_core::ProcessKey;
use sweeploom_rewind::{HostAt, Presence, ProcTail, Subject, Tail};

use super::{Mode, clock};
use crate::app::SweepLoomApp;
use crate::nav::Nav;
use crate::prefs::Prefs;
use crate::widgets::cpu_cores::{self, CoreHistory};

/// Text of the header pill while rewound.
pub(crate) struct PillText {
    /// How long ago the shown moment was: `2 m 14 s`.
    pub age: String,
    /// Its local time: `14:03:12`.
    pub at: String,
}

/// Window width from which the pill and the bar readout use their long form.
const WIDE_FROM: f32 = 900.0;

/// True when the page is wide enough for the long pill and the full readout.
/// The page is the window minus the sidebar (212) and two margins (24).
pub(crate) fn wide_page(ctx: &egui::Context) -> bool {
    ctx.input(|input| input.viewport_rect().width()) - 212.0 - 48.0 >= WIDE_FROM
}

/// Screens that draw the shown moment. Every other screen draws inside
/// `with_live` and always shows now.
pub(crate) fn timeline_screen(app: &SweepLoomApp) -> bool {
    use crate::screens::{BrowserPane, HistoryView, ProcessView};
    use crate::watch::WatchView;
    match app.nav {
        Nav::Overview | Nav::Sessions | Nav::Network => true,
        Nav::History => app.history_view == HistoryView::Activity,
        Nav::Watch => app.watch.view() == WatchView::Alerts,
        Nav::Browser => {
            app.browser.pane == BrowserPane::Processes
                && app.browser.process_view == ProcessView::Tree
        }
        _ => false,
    }
}

/// The timeline bar shows here and now.
pub(crate) fn bar_visible(app: &SweepLoomApp) -> bool {
    let p: &Prefs = &app.prefs;
    p.rewind.enabled
        && p.rewind.show_bar
        && !app.rewind.is_inert()
        && (super::bar::READY || app.rewind.is_fake())
        && timeline_screen(app)
}

/// The cursor: where the user put it, or the shown time once the moment arrived.
pub(crate) fn cursor(app: &SweepLoomApp) -> Option<SystemTime> {
    match app.rewind.mode {
        Mode::Paused { at, .. } => Some(at),
        Mode::Live => None,
    }
}

/// `cursor` in unix milliseconds.
pub(crate) fn cursor_ms(app: &SweepLoomApp) -> Option<u64> {
    cursor(app).map(sweeploom_rewind::unix_ms)
}

/// Time of the frame on screen.
pub(crate) fn shown_at(app: &SweepLoomApp) -> Option<SystemTime> {
    match app.rewind.mode {
        Mode::Paused { shown_at, .. } => Some(shown_at),
        Mode::Live => None,
    }
}

/// The time views format ages against: the shown time while rewound, else now.
pub(crate) fn view_now(app: &SweepLoomApp) -> SystemTime {
    shown_at(app).unwrap_or_else(SystemTime::now)
}

/// Oldest frame the timeline still holds.
pub(crate) fn oldest(app: &SweepLoomApp) -> Option<SystemTime> {
    let handle = app.rewind.handle.as_ref()?;
    handle.shared().try_lock().ok()?.oldest
}

/// The shown moment is older than anything kept (paused longer than the
/// window, or cut by the memory cap).
pub(crate) fn out_of_window(app: &SweepLoomApp) -> bool {
    match (shown_at(app), oldest(app)) {
        (Some(shown), Some(oldest)) => shown < oldest,
        _ => false,
    }
}

/// Host meters of the shown moment. Empty when live: live views read their own meters.
pub(crate) fn host_at(app: &SweepLoomApp) -> HostAt {
    if app.rewind.is_rewound() {
        app.rewind.shown.host
    } else {
        HostAt::default()
    }
}

/// Image name of a process as the screens show it (the shown moment).
pub(crate) fn shown_name(app: &SweepLoomApp, key: ProcessKey) -> Option<String> {
    let shown = app.snapshot.as_ref()?;
    shown
        .processes
        .iter()
        .find(|process| process.key == key)
        .map(|process| process.name.clone())
}

/// The 60 frames ending at the shown moment.
pub(crate) fn tail(app: &SweepLoomApp) -> Option<&Tail> {
    app.rewind.shown.tail.as_ref()
}

/// One process's recent history at the shown moment.
pub(crate) fn proc_tail(app: &SweepLoomApp, key: ProcessKey) -> Option<&ProcTail> {
    app.rewind.shown.procs.get(&key)
}

/// The per-core history the Overview cores card draws: built from the shown
/// moment's series while rewound, else the live history kept in `ctx`.
pub(crate) fn core_history(app: &SweepLoomApp, ctx: &egui::Context) -> CoreHistory {
    let shown = tail(app).zip(app.snapshot.as_ref().map(|snapshot| &snapshot.cpu));
    match (shown, &app.rewind.shown.cores) {
        (Some((tail, cpu)), _) => CoreHistory::from_tail(tail, cpu.split, cpu.physical_cores),
        (None, Some(frozen)) => frozen.clone(),
        (None, None) => cpu_cores::history(ctx),
    }
}

/// Whether `subject` existed at the shown moment. `Present` live.
pub(crate) fn presence(app: &SweepLoomApp, subject: &Subject) -> Presence {
    let (Some(at), Some(handle)) = (shown_at(app), app.rewind.handle.as_ref()) else {
        return Presence::Present;
    };
    let shared = handle.shared();
    shared
        .try_lock()
        .map_or(Presence::Unknown, |shared| shared.presence(subject, at))
}

/// First and last frame that showed `subject`, when the timeline knows it.
pub(crate) fn lifetime(app: &SweepLoomApp, subject: &Subject) -> Option<(SystemTime, SystemTime)> {
    let shared = app.rewind.handle.as_ref()?.shared();
    let guard = shared.try_lock().ok()?;
    guard.span(subject)
}

/// An alert that first fired after the shown moment is hidden from the list.
pub(crate) fn alert_visible(app: &SweepLoomApp, first_seen: SystemTime) -> bool {
    shown_at(app).is_none_or(|at| first_seen <= at)
}

/// Ends multi-line copies made while rewound.
pub(crate) fn copy_suffix(app: &SweepLoomApp) -> Option<String> {
    Some(format!(
        "As of {} (SweepLoom timeline)",
        clock::hms(shown_at(app)?)
    ))
}

/// The mark charts draw at the shown moment: its time and a caption.
pub(crate) fn chart_mark(app: &SweepLoomApp) -> Option<(SystemTime, &'static str)> {
    shown_at(app).map(|at| (at, "shown"))
}

/// The pill text while rewound.
pub(crate) fn pill(app: &SweepLoomApp) -> Option<PillText> {
    let at = shown_at(app)?;
    let age = SystemTime::now()
        .duration_since(at)
        .unwrap_or(Duration::ZERO);
    Some(PillText {
        age: clock::ago(age),
        at: clock::hms(at),
    })
}
