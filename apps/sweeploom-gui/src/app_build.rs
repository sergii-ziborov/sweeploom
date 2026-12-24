//! Initial application state. Split from `app.rs` to keep the constructor short.

use std::collections::{HashMap, HashSet};
use std::time::Instant;

use sweeploom_core::{LiveSession, ObservationTracker};
use sweeploom_history::HistoryStore;
use sweeploom_platform::UserLocations;
use sweeploom_process::{ProcessSampler, ProcessSnapshotSet, volume_space};

use super::SweepLoomApp;
use crate::live;
use crate::nav::Nav;
use crate::prefs::Prefs;
use crate::scan_history::{SavedScan, ScanHistory};
use crate::screens::{AiGroup, BrowserUi};

/// Everything loaded before the first frame.
pub(super) struct Boot {
    pub sampler: ProcessSampler,
    pub snapshot: ProcessSnapshotSet,
    pub sessions: Vec<LiveSession>,
    pub saved: Option<SavedScan>,
    pub cached_projects: Vec<std::path::PathBuf>,
    pub scan_history: ScanHistory,
    pub locations: UserLocations,
    pub prefs: Prefs,
    pub folder_access: crate::folder_access::FolderAccess,
    pub start_hidden: bool,
}

pub(super) fn build(b: Boot) -> SweepLoomApp {
    SweepLoomApp {
        nav: Nav::Overview,
        history_view: Default::default(),
        sampler: Some(b.sampler),
        live_rx: None,
        last_sample: Instant::now(),
        last_quiet: Instant::now(),
        last_tray_sample: None,
        snapshot: Some(b.snapshot),
        sample_period: None,
        sessions: b.sessions,
        session_board: Default::default(),
        node_versions: Default::default(),
        selected_session: None,
        group_raw: false,
        session_search: String::new(),
        show_all_apps: false,
        sorts: Default::default(),
        project_sizes: Default::default(),
        ai_group: AiGroup::Tool,
        collapsed_ai_groups: HashSet::new(),
        expanded_history: HashSet::new(),
        expanded_sessions: HashSet::new(),
        selected_explorer: HashSet::new(),
        disk_actions: Default::default(),
        native_cleanup: Default::default(),
        expanded_explorer: HashSet::new(),
        explorer_folder: None,
        history: HistoryStore::default(),
        history_board: Default::default(),
        inventory: b.saved.as_ref().map(|saved| saved.report.clone()),
        inventory_error: None,
        inventory_at: b.saved.as_ref().map(|saved| saved.at),
        inventory_cached: b.saved.is_some(),
        disk_history_filter: String::new(),
        disk_history_selected: None,
        scan_root: initial_root(b.saved.as_ref(), &b.locations, &b.folder_access),
        watch: crate::watch::Watch::new(&b.locations),
        settings_view: Default::default(),
        disks: crate::disks::DisksScreen::new(),
        drives: crate::drives::Drives::new(&b.locations, &b.prefs, false),
        tray_panel: Default::default(),
        vault_view: Default::default(),
        tray_parts: Default::default(),
        main_hwnd: None,
        scan_history: b.scan_history,
        locations: b.locations,
        confirm_terminate: false,
        pending_stop: None,
        observation: ObservationTracker::default(),
        confirm_force: false,
        pending_force: None,
        action_message: None,
        review: Vec::new(),
        last_receipt: None,
        last_cleanup_summary: None,
        targets: Default::default(),
        planned_keys: HashSet::new(),
        helper_keys: HashSet::new(),
        confirm_planned: false,
        confirm_helpers: false,
        browser: BrowserUi::default(),
        startup: Default::default(),
        services: Default::default(),
        current_project: live::current_project(),
        project_roots: b.cached_projects,
        last_busy: HashMap::new(),
        volumes: volume_space(),
        volumes_live: crate::volumes_live::VolumesLive::new(),
        vitals: crate::vitals::Vitals::new(),
        gate: crate::metrics_gate::Gate::new(),
        scanning: false,
        scan_entries: 0,
        scan_bytes: 0,
        scan_hint: String::new(),
        ai_offers: None,
        ai_listing: false,
        quick_fill: crate::quick_fill::QuickFill::new(&b.prefs),
        rewind: crate::rewind::Rewind::new(&b.prefs.rewind),
        prefs: b.prefs,
        folder_access: b.folder_access,
        hidden: false,
        hid_at: Instant::now(),
        tray: None,
        force_quit: false,
        start_hidden: b.start_hidden,
        scan_rx: None,
        rebuild_rx: None,
        scan_stop: None,
        apply_rx: None,
        ai_rx: None,
        advisory: Default::default(),
        vault: crate::screens::VaultScreen::default(),
        inspect: Default::default(),
        net: Default::default(),
    }
}
fn initial_root(
    saved: Option<&SavedScan>,
    locations: &UserLocations,
    access: &crate::folder_access::FolderAccess,
) -> String {
    // Last scanned root, else the default root.
    saved.map_or_else(
        || default_root(locations, access),
        |saved| saved.report.root.display().to_string(),
    )
}

/// Explorer starts at home, or at the first granted folder in the App Store edition.
fn default_root(locations: &UserLocations, access: &crate::folder_access::FolderAccess) -> String {
    if !crate::edition::STORE {
        return locations.home.display().to_string();
    }
    access
        .active()
        .first()
        .map_or_else(String::new, |path| path.display().to_string())
}

/// An app with default prefs, an empty snapshot, no threads and no disk reads.
#[cfg(test)]
pub(crate) fn for_tests() -> SweepLoomApp {
    let scratch = std::env::temp_dir().join("sweeploom-test-app");
    let locations = UserLocations {
        home: scratch.clone(),
        downloads: None,
        temp: scratch.clone(),
        cache: None,
        app_config: scratch.join("config"),
        app_data: scratch.join("data"),
    };
    let snapshot = ProcessSnapshotSet {
        captured_at: std::time::SystemTime::now(),
        processes: Vec::new(),
        memory: Default::default(),
        cpu: Default::default(),
        total_rss_bytes: 0,
    };
    let mut app = build(Boot {
        sampler: ProcessSampler::new(),
        snapshot,
        sessions: Vec::new(),
        saved: None,
        cached_projects: Vec::new(),
        scan_history: ScanHistory::load(scratch.join("data").join("scan-history.json")),
        locations,
        prefs: Prefs::default(),
        folder_access: Default::default(),
        start_hidden: false,
    });
    app.watch = crate::watch::Watch::inert();
    app.volumes_live = crate::volumes_live::VolumesLive::inert();
    app.disks = crate::disks::DisksScreen::for_tests();
    app.vitals = crate::vitals::Vitals::for_tests();
    app.drives = crate::drives::Drives::inert();
    app.vault = crate::screens::VaultScreen::for_tests();
    app.rewind = crate::rewind::Rewind::inert();
    app.startup
        .report
        .seed(crate::screens::inventory_fixtures::empty_startup());
    app.services
        .report
        .seed(crate::screens::inventory_fixtures::empty_services());
    app
}

/// `for_tests` with every job state set so that drawing any screen never
/// spawns a thread or touches the disk: the AI listing is done and empty, the
/// vault does not read its session or watch its
/// folder, and every native Cleanup pane has finished listing.
#[cfg(test)]
pub(crate) fn for_layout_tests() -> SweepLoomApp {
    let mut app = for_tests();
    app.ai_offers = Some(Vec::new());
    app.ai_listing = false;
    app.native_cleanup.settle();
    app.startup
        .report
        .seed(crate::screens::inventory_fixtures::startup());
    app.services
        .report
        .seed(crate::screens::inventory_fixtures::services());
    app
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn layout_tests_start_with_every_job_idle() {
        let app = for_layout_tests();
        assert!(app.ai_offers.as_ref().is_some_and(Vec::is_empty));
        assert!(!app.ai_listing);
        assert!(!app.vault.watch && !app.vault.busy());
        assert!(app.scan_rx.is_none() && app.live_rx.is_none() && app.advisory.rx.is_none());
    }

    #[test]
    fn plain_test_apps_have_an_inert_watch() {
        let app = for_tests();
        assert!(!app.watch.wants_live(&app.prefs));
    }
}
