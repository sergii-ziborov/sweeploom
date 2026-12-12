//! Inspector modal: one process or session, three tabs. State machine and entry points.
//!
//! `show` takes the open state out of the app for the duration of a frame, so
//! views can borrow the app freely; actions come back and `apply` folds them in.

use std::collections::HashSet;
use std::path::PathBuf;
use std::time::{Instant, SystemTime};

use eframe::egui;
use sweeploom_core::{LiveSession, ProcessKey, ProcessSnapshot, SessionId};
use sweeploom_process::ProcessSnapshotSet;

use crate::app::SweepLoomApp;

mod action;
mod apply;
mod body;
mod disk;
mod disk_job;
mod disk_rows;
mod disk_state;
mod disk_tree;
mod facts;
#[cfg(any(test, debug_assertions))]
mod fixtures;
mod ghost;
mod header;
mod header_model;
mod io_graph;
mod io_series;
mod io_track;
mod keys;
mod modal;
mod overview_process;
mod parts;
mod scope;
mod view;

#[cfg(test)]
mod contract_tests;
#[cfg(test)]
mod disk_job_tests;
#[cfg(test)]
mod disk_tree_tests;
#[cfg(test)]
mod render_disk_tests;
#[cfg(test)]
mod render_tests;
#[cfg(test)]
mod tests;

pub(crate) use action::Action;
#[cfg(debug_assertions)]
pub(crate) use disk_job::DiskEntry;
pub(crate) use facts::page_url;
pub(crate) use header::close_button;
pub(crate) use modal::{backdrop, hairline, show, surface};

static NEXT_SERIAL: std::sync::atomic::AtomicU64 = std::sync::atomic::AtomicU64::new(1);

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

/// Last data seen for the subject, kept for the exited view.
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
    last_at: Option<SystemTime>,
    gone_since: Option<Instant>,
    confirm_stop: bool,
    return_focus: Option<egui::Id>,
    opened_at: Instant,
    net: crate::netview::ModalNet,
    disk_ui: DiskUi,
    note: Option<String>,
    /// Text field that had focus at the end of the last frame. egui drops focus on
    /// Esc before the app sees the key, so the modal remembers it.
    field_focus: Option<egui::Id>,
    /// Distinct per open, so scroll positions start at the top.
    serial: u64,
}

/// Modal state. Closed when `open` is `None`.
#[derive(Default)]
pub(crate) struct Inspect {
    open: Option<Open>,
    disk: disk_job::DiskJob,
    io: io_track::IoTrack,
    /// Window and tab titles of the open session. Dropped when the modal closes.
    pub(crate) titles: crate::open_titles::OpenTitles,
}

impl Open {
    fn new(subject: Subject, tab: InspectTab, from: Option<egui::Id>) -> Self {
        Self {
            subject,
            tab,
            scope: Scope::All,
            ghost: None,
            last: None,
            last_at: None,
            gone_since: None,
            confirm_stop: false,
            return_focus: from,
            opened_at: Instant::now(),
            net: crate::netview::ModalNet::default(),
            disk_ui: DiskUi::default(),
            note: None,
            field_focus: None,
            serial: NEXT_SERIAL.fetch_add(1, std::sync::atomic::Ordering::Relaxed),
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

    /// Open a process that already ended. History only lists live processes today,
    /// so the first caller is the Network package's flow rows.
    #[cfg(any(test, debug_assertions))]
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

    /// Open the Network tab with a filter such as `port:5173`. Listening
    /// sockets are shown: the filter is how a listener is reached.
    pub(crate) fn open_filtered(
        &mut self,
        subject: Subject,
        filter: String,
        from: Option<egui::Id>,
    ) {
        self.open(subject, InspectTab::Network, from);
        if let Some(open) = &mut self.open {
            open.net.filter = filter;
            open.net.listeners = true;
        }
    }

    /// Open the Network tab on the Map view (shot tour only: a map click now
    /// opens the node modal).
    #[cfg(debug_assertions)]
    pub(crate) fn open_map(&mut self, subject: Subject, from: Option<egui::Id>) {
        self.open(subject, InspectTab::Network, from);
        if let Some(open) = &mut self.open {
            open.net.view = crate::netview::ModalView::Map;
        }
    }

    /// Close and drop the disk cache and the I/O probe.
    pub(crate) fn close(&mut self) {
        self.open = None;
        self.disk = disk_job::DiskJob::default();
        self.io = io_track::IoTrack::default();
        self.titles.clear();
    }

    pub(crate) fn is_open(&self) -> bool {
        self.open.is_some()
    }

    /// The Network tab state of the open Inspector.
    pub(crate) fn net(&self) -> Option<&crate::netview::ModalNet> {
        self.open.as_ref().map(|open| &open.net)
    }

    /// The Network tab state of the open Inspector, for the node modal.
    #[allow(dead_code)]
    pub(crate) fn net_mut(&mut self) -> Option<&mut crate::netview::ModalNet> {
        self.open.as_mut().map(|open| &mut open.net)
    }

    /// Narrow the open Inspector to one member and show its Overview. The node
    /// modal's "Inspect app" uses it when that process is already in scope.
    #[allow(dead_code)]
    pub(crate) fn focus(&mut self, key: ProcessKey) {
        if let Some(open) = &mut self.open {
            open.scope = Scope::One(key);
            open.confirm_stop = false;
            open.last_at = None;
            open.tab = InspectTab::Overview;
        }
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

    /// Process keys the current scope covers. Used by the Network package.
    #[allow(dead_code)]
    pub(crate) fn scope_keys(&self, app: &SweepLoomApp) -> Vec<ProcessKey> {
        self.open
            .as_ref()
            .map_or_else(Vec::new, |open| scope::keys(open, app))
    }

    /// Test and shot hook: seed a Disk tab listing. A refused listing also seeds
    /// readable I/O, so the tiles show the case where only the files are denied.
    #[cfg(debug_assertions)]
    pub(crate) fn inject_fake_disk(&mut self, key: ProcessKey, entry: DiskEntry) {
        if matches!(entry.listing, sweeploom_procio::Listing::Denied(_)) {
            fixtures::seed_io(&mut self.io, key, Instant::now());
        }
        self.disk.inject(key, entry);
    }
}
