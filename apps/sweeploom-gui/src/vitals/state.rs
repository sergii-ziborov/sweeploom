//! UI state of the open modal and the per-frame hand-off with the sampler thread.

use std::time::Duration;

use eframe::egui;
use sweeploom_core::ProcessKey;
use sweeploom_process::ProcessSnapshotSet;

use super::{Focus, Range, Tab, Vital, Vitals};
use crate::app::SweepLoomApp;
use crate::inspect::Subject;
use crate::nav::Nav;

/// How many processes the memory views ask private bytes and commit for.
const TRACKED: usize = 48;

/// What the open modal shows and where its selection is.
#[derive(Clone, Debug, Default)]
pub(crate) struct View {
    /// History range of every chart.
    pub range: Range,
    /// Apps tabs list sessions instead of processes.
    pub sessions: bool,
    /// Memory › Apps ordering: 0 working set, 1 private, 2 commit, 3 growth.
    pub sort: usize,
    /// Network › Apps process order; live counter changes do not reshuffle it.
    pub net_apps_order: Vec<ProcessKey>,
    /// Selected table row.
    pub selected: Option<usize>,
    /// Rows of the table drawn last frame.
    pub rows: usize,
    /// Enter was pressed: open the selected row.
    pub enter: bool,
    /// Scroll the table to this row once.
    pub scroll: Option<usize>,
    /// Row the modal was opened on.
    pub focus_subject: Option<Subject>,
}

impl View {
    /// A fresh view for a modal opened on `focus`.
    pub(crate) fn opened(focus: &Focus, keep_range: Range) -> Self {
        Self {
            range: keep_range,
            sessions: matches!(focus, Focus::Session(_)),
            focus_subject: match focus {
                Focus::Session(id) => Some(Subject::Session(*id)),
                Focus::Process(key) => Some(Subject::Process(*key)),
                _ => None,
            },
            ..Self::default()
        }
    }
}

impl Vitals {
    /// Remember which processes are worth a memory read and the compressed store's size: the
    /// largest working sets, plus the largest private bytes and every grower seen last time, so a
    /// process with little RAM but a growing private heap stays in the Private and Growth sorts.
    pub(super) fn take_sample(&mut self, snapshot: &ProcessSnapshotSet) {
        let mut procs: Vec<_> = snapshot.processes.iter().collect();
        procs.sort_by_key(|p| std::cmp::Reverse(p.rss_bytes));
        let mut pids: Vec<u32> = procs.iter().take(TRACKED).map(|p| p.pid).collect();
        let alive: std::collections::HashSet<u32> = procs.iter().map(|p| p.pid).collect();
        let mut known: Vec<(u32, u64, bool)> = (self.latest().iter())
            .flat_map(|now| now.proc_mem.iter())
            .filter(|m| alive.contains(&m.pid))
            .map(|m| {
                let growing = m.growth_bps.is_some_and(|b| b > 1024.0);
                (m.pid, m.private_bytes.unwrap_or(0), growing)
            })
            .collect();
        known.sort_by_key(|k| std::cmp::Reverse(k.1));
        for (rank, (pid, _, growing)) in known.into_iter().enumerate() {
            if (growing || rank < TRACKED) && !pids.contains(&pid) {
                pids.push(pid);
            }
        }
        // A few more each time, in turn, so a process with a small working set but a large or
        // growing private heap is found within a few samples and then stays.
        let mut rest: Vec<u32> = alive.into_iter().filter(|p| !pids.contains(p)).collect();
        rest.sort_unstable();
        if !rest.is_empty() {
            let start = self.sweep % rest.len();
            pids.extend(
                rest.iter()
                    .cycle()
                    .skip(start)
                    .take(TRACKED.min(rest.len())),
            );
            self.sweep = start + TRACKED;
        }
        self.pids = pids;
        self.compressed = snapshot
            .processes
            .iter()
            .find(|p| p.name.eq_ignore_ascii_case("Memory Compression"))
            .map(|p| p.rss_bytes);
    }
}

/// Start the sampler in a real app, tell it what to read and copy what it published.
pub(super) fn exchange(app: &mut SweepLoomApp, ctx: &egui::Context) {
    let fast = app.vitals.current() == Some((Vital::Disk, Tab::Activity));
    if fast != app.vitals.fast {
        app.vitals.fast = fast;
        crate::disks::activity::want_fast(app, fast);
    }
    let vitals = &mut app.vitals;
    if vitals.inert {
        return;
    }
    if vitals.sampler.is_none() && !shots_running() {
        vitals.sampler = Some(super::sampler::Handle::start(
            app.gate.clone(),
            app.locations.app_data.clone(),
            ctx.clone(),
        ));
    }
    let Some(handle) = &vitals.sampler else {
        return;
    };
    let open = vitals.open.as_ref().map(|open| open.vital);
    let mut shared = handle.lock();
    shared.wants.detail = open.is_some();
    shared.wants.gpu = open == Some(Vital::Gpu) || matches!(app.nav, Nav::Overview | Nav::Sessions);
    shared.wants.pids.clone_from(&vitals.pids);
    if shared.version != vitals.seen {
        vitals.seen = shared.version;
        vitals.latest = shared.now.clone();
        vitals.rings = shared.rings.clone();
        vitals.extra = shared.extra.clone();
    }
    vitals.gpu_present = shared.gpu_present;
    drop(shared);
    vitals.note_npu();
    if open.is_some() {
        ctx.request_repaint_after(Duration::from_millis(500));
    }
}

fn shots_running() -> bool {
    cfg!(debug_assertions) && std::env::var_os("SWEEPLOOM_SHOTS").is_some()
}

/// Keys while a modal is open and the Inspector is not on top: Ctrl+1..4 tabs, Up/Down rows,
/// Enter opens the selected row, F5 asks the sampler for a fresh point.
pub(super) fn keys(app: &mut SweepLoomApp, ctx: &egui::Context) {
    if app.inspect.is_open() || ctx.memory(|m| m.focused().is_some()) {
        return;
    }
    let Some((vital, _)) = app.vitals.current() else {
        return;
    };
    let pressed = |key| ctx.input_mut(|i| i.consume_key(egui::Modifiers::NONE, key));
    let ctrl = |key| ctx.input_mut(|i| i.consume_key(egui::Modifiers::COMMAND, key));
    for (n, key) in [
        egui::Key::Num1,
        egui::Key::Num2,
        egui::Key::Num3,
        egui::Key::Num4,
    ]
    .into_iter()
    .enumerate()
    {
        if ctrl(key)
            && let Some(tab) = vital.tabs_on(app.vitals.npu_present()).get(n)
        {
            app.vitals.set_tab(*tab);
        }
    }
    let view = &mut app.vitals.view;
    if pressed(egui::Key::ArrowDown) && view.rows > 0 {
        view.selected = Some(view.selected.map_or(0, |s| (s + 1).min(view.rows - 1)));
        view.scroll = view.selected;
    }
    if pressed(egui::Key::ArrowUp) && view.rows > 0 {
        view.selected = Some(view.selected.map_or(0, |s| s.saturating_sub(1)));
        view.scroll = view.selected;
    }
    if pressed(egui::Key::Enter) {
        view.enter = true;
    }
    if pressed(egui::Key::F5) {
        app.gate.want(
            crate::metrics_gate::Who::Host,
            crate::metrics_gate::Level::Live,
        );
    }
}

/// The tab changed: forget the selection.
pub(super) fn tab_changed(view: &mut View, _tab: Tab) {
    view.selected = None;
    view.scroll = None;
    view.enter = false;
    view.net_apps_order.clear();
}
