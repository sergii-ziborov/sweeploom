//! Inspector modal: one process or session, three tabs. State machine and entry points.
//!
//! Contract module: views are filled in by later packages.
#![allow(dead_code)]

use std::collections::HashSet;
use std::path::PathBuf;
use std::time::{Instant, SystemTime};

use eframe::egui;
use sweeploom_core::{LiveSession, ProcessKey, ProcessSnapshot, SessionId};
use sweeploom_process::ProcessSnapshotSet;

use crate::app::SweepLoomApp;

mod disk_job;
mod io_track;

pub(crate) use disk_job::DiskEntry;

/// What the modal is about.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash)]
pub(crate) enum Subject {
    /// One process.
    Process(ProcessKey),
    /// A logical session.
    Session(SessionId),
}

/// Modal tab.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash, Default)]
pub(crate) enum InspectTab {
    /// Facts and tiles.
    #[default]
    Overview,
    /// Connections.
    Network,
    /// Open files and I/O.
    Disk,
}

/// Which members of a session a tab covers.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash)]
pub(crate) enum Scope {
    /// Every member.
    All,
    /// One member.
    One(ProcessKey),
}

/// A process that is no longer running.
#[derive(Clone, Debug)]
pub(crate) struct Ghost {
    /// Image name.
    pub name: String,
    /// Pid it had.
    pub pid: u32,
    /// Start time.
    pub started: SystemTime,
    /// End time, when known.
    pub ended: Option<SystemTime>,
}

/// Last data seen for the subject, kept for the Not-running view.
#[derive(Clone, Debug, Default)]
struct Frozen {
    processes: Vec<ProcessSnapshot>,
    session: Option<LiveSession>,
}

/// Disk tab view state.
#[derive(Default)]
struct DiskUi {
    expanded: HashSet<PathBuf>,
    filter: String,
}

struct Open {
    subject: Subject,
    tab: InspectTab,
    scope: Scope,
    ghost: Option<Ghost>,
    last: Option<Frozen>,
    gone_since: Option<Instant>,
    confirm_stop: bool,
    return_focus: Option<egui::Id>,
    opened_at: Instant,
    net: crate::netview::ModalNet,
    disk_ui: DiskUi,
}

/// Requests a view hands back to the modal.
#[derive(Clone, Debug)]
pub(crate) enum Action {
    /// Close the modal.
    Close,
    /// Change scope.
    Scope(Scope),
    /// Change tab.
    Tab(InspectTab),
    /// Replace the subject.
    Subject(Subject, Scope),
    /// Stop these processes.
    Stop(Vec<ProcessKey>),
    /// Reveal a path.
    OpenPath(PathBuf),
    /// Copy text.
    Copy(String),
    /// Set the Network tab filter.
    Filter(String),
}

/// Modal state. Closed when `open` is `None`.
#[derive(Default)]
pub(crate) struct Inspect {
    open: Option<Open>,
    disk: disk_job::DiskJob,
    io: io_track::IoTrack,
}

impl Open {
    fn new(subject: Subject, tab: InspectTab, from: Option<egui::Id>) -> Self {
        Self {
            subject,
            tab,
            scope: Scope::All,
            ghost: None,
            last: None,
            gone_since: None,
            confirm_stop: false,
            return_focus: from,
            opened_at: Instant::now(),
            net: crate::netview::ModalNet::default(),
            disk_ui: DiskUi::default(),
        }
    }
}

impl Inspect {
    /// Open on `subject`. Opening while open replaces the subject and keeps the
    /// Network state only when the subject is unchanged.
    pub(crate) fn open(&mut self, subject: Subject, tab: InspectTab, from: Option<egui::Id>) {
        let mut next = Open::new(subject, tab, from);
        if let Some(old) = self.open.take()
            && old.subject == subject
        {
            next.net = old.net;
        }
        self.open = Some(next);
    }

    /// Open a process that already ended, from History.
    pub(crate) fn open_ghost(&mut self, key: ProcessKey, ghost: Ghost, from: Option<egui::Id>) {
        self.open(Subject::Process(key), InspectTab::Overview, from);
        if let Some(open) = &mut self.open {
            open.ghost = Some(ghost);
        }
    }

    /// Open the Network tab with one flow selected.
    pub(crate) fn open_flow(
        &mut self,
        key: ProcessKey,
        flow: crate::netview::FlowKey,
        from: Option<egui::Id>,
    ) {
        self.open(Subject::Process(key), InspectTab::Network, from);
        if let Some(open) = &mut self.open {
            open.net.selected = Some(flow);
        }
    }

    /// Open the Network tab with a filter such as `port:5173`.
    pub(crate) fn open_filtered(
        &mut self,
        subject: Subject,
        filter: String,
        from: Option<egui::Id>,
    ) {
        self.open(subject, InspectTab::Network, from);
        if let Some(open) = &mut self.open {
            open.net.filter = filter;
        }
    }

    /// Close and drop the disk cache and the I/O probe.
    pub(crate) fn close(&mut self) {
        self.open = None;
        self.disk = disk_job::DiskJob::default();
        self.io = io_track::IoTrack;
    }

    pub(crate) fn is_open(&self) -> bool {
        self.open.is_some()
    }

    /// Live sampling must keep running while the modal is open.
    pub(crate) fn wants_live(&self) -> bool {
        self.is_open()
    }

    /// Feed one live sample to the I/O probe.
    pub(crate) fn on_sample(&mut self, snapshot: &ProcessSnapshotSet) {
        if self.is_open() {
            self.io.on_sample(snapshot);
        }
    }

    /// Process keys the current scope covers.
    pub(crate) fn scope_keys(&self, app: &SweepLoomApp) -> Vec<ProcessKey> {
        let Some(open) = &self.open else {
            return Vec::new();
        };
        match (open.subject, open.scope) {
            (Subject::Process(key), _) | (Subject::Session(_), Scope::One(key)) => vec![key],
            (Subject::Session(id), Scope::All) => app
                .sessions
                .iter()
                .find(|session| session.id == id)
                .map_or_else(Vec::new, |session| session.processes.clone()),
        }
    }

    /// Test and shot hook: seed a Disk tab listing.
    #[cfg(debug_assertions)]
    pub(crate) fn inject_fake_disk(&mut self, key: ProcessKey, entry: DiskEntry) {
        self.disk.cache.insert(key, entry);
    }
}

/// Draw after `CentralPanel`. No-op when closed.
pub(crate) fn show(ctx: &egui::Context, app: &mut SweepLoomApp) {
    let Some(mut open) = app.inspect.open.take() else {
        return;
    };
    let actions = draw(ctx, &open);
    let keep = apply(ctx, &mut open, actions);
    debug_assert!(
        app.inspect.open.is_none(),
        "views must not reopen the modal"
    );
    if keep && app.inspect.open.is_none() {
        app.inspect.open = Some(open);
    } else if let Some(id) = open.return_focus.filter(|_| !keep) {
        ctx.memory_mut(|memory| memory.request_focus(id));
    }
}

fn draw(ctx: &egui::Context, open: &Open) -> Vec<Action> {
    let mut actions = Vec::new();
    let modal = egui::Modal::new(egui::Id::new("sweeploom-inspect")).show(ctx, |ui| {
        ui.set_width(520.0);
        ui.horizontal(|ui| {
            ui.heading(match open.subject {
                Subject::Process(_) => "Process",
                Subject::Session(_) => "Session",
            });
            ui.with_layout(egui::Layout::right_to_left(egui::Align::Center), |ui| {
                if ui.button("Close").clicked() {
                    actions.push(Action::Close);
                }
            });
        });
    });
    if modal.should_close() {
        actions.push(Action::Close);
    }
    actions
}

fn apply(ctx: &egui::Context, open: &mut Open, actions: Vec<Action>) -> bool {
    let mut keep = true;
    for action in actions {
        match action {
            Action::Close => keep = false,
            Action::Scope(scope) => open.scope = scope,
            Action::Tab(tab) => open.tab = tab,
            Action::Subject(subject, scope) => {
                open.subject = subject;
                open.scope = scope;
            }
            Action::Filter(filter) => open.net.filter = filter,
            Action::Copy(text) => ctx.copy_text(text),
            Action::Stop(_) | Action::OpenPath(_) => {}
        }
    }
    keep
}

#[cfg(test)]
mod tests {
    use super::*;

    fn key(pid: u32) -> ProcessKey {
        ProcessKey {
            pid,
            started_at_unix_ms: 1,
        }
    }

    #[test]
    fn open_replace_and_close() {
        let mut inspect = Inspect::default();
        assert!(!inspect.wants_live());
        inspect.open(Subject::Process(key(1)), InspectTab::Network, None);
        assert!(inspect.wants_live());
        inspect.open_filtered(Subject::Process(key(1)), "port:80".to_owned(), None);
        assert_eq!(
            inspect.open.as_ref().map(|o| o.net.filter.as_str()),
            Some("port:80")
        );
        inspect.close();
        assert!(!inspect.is_open());
    }

    #[test]
    fn modal_draws_and_closes_on_an_app_built_for_tests() {
        let mut app = crate::app::for_tests();
        app.inspect
            .open(Subject::Session(SessionId(7)), InspectTab::Overview, None);
        let ctx = egui::Context::default();
        let _ = ctx.run(egui::RawInput::default(), |ctx| show(ctx, &mut app));
        assert!(app.inspect.is_open());
        app.inspect.close();
        let _ = ctx.run(egui::RawInput::default(), |ctx| show(ctx, &mut app));
        assert!(!app.inspect.is_open());
    }
}
