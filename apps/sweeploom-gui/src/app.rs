//! Application state. Screens live in `screens/`.

use std::collections::{HashMap, HashSet};
use std::path::PathBuf;
use std::time::{Instant, SystemTime};

use eframe::egui;

use crossbeam_channel::Receiver;
use sweeploom_ai::AiOffer;
use sweeploom_core::{
    LiveSession, ObservationTracker, PendingTermination, ProcessKey, ProjectId, Receipt, SessionId,
};
use sweeploom_dev::ReviewRow;
use sweeploom_history::HistoryStore;
use sweeploom_platform::UserLocations;
use sweeploom_process::{ProcessSampler, ProcessSnapshotSet};
use sweeploom_storage::InventoryReport;

use crate::chrome;
use crate::live;
use crate::nav::Nav;
use crate::prefs::Prefs;
use crate::scan_job::{RebuildMsg, ScanMsg};
use crate::screens::{AiGroup, BrowserUi};
use crate::theme;
use crate::tray::{self, TrayIconHandle};

#[path = "app_build.rs"]
mod build;
#[path = "app_live.rs"]
mod live_state;
#[path = "app_startup.rs"]
mod startup;
#[cfg(test)]
#[allow(unused_imports)]
pub(crate) use build::{for_layout_tests, for_tests};

/// Live UI application.
pub struct SweepLoomApp {
    pub(crate) nav: Nav,
    pub(crate) history_view: crate::screens::HistoryView,
    /// `None` while a sample is running on the background thread.
    pub(crate) sampler: Option<ProcessSampler>,
    /// In-flight process sample. Applied on a frame that is not scrolling.
    pub(crate) live_rx: Option<Receiver<live_state::LiveFetch>>,
    pub(crate) last_sample: Instant,
    pub(crate) last_quiet: Instant,
    /// The last sample taken in the tray for the timeline alone (not Watch's).
    pub(crate) last_tray_sample: Option<Instant>,
    pub(crate) snapshot: Option<ProcessSnapshotSet>,
    /// Elapsed time behind the current per-process disk deltas.
    pub(crate) sample_period: Option<std::time::Duration>,
    pub(crate) sessions: Vec<LiveSession>,
    pub(crate) session_board: crate::screens::SessionBoard,
    pub(crate) node_versions: crate::node_versions::NodeVersions,
    pub(crate) selected_session: Option<SessionId>,
    pub(crate) group_raw: bool,
    pub(crate) session_search: String,
    pub(crate) show_all_apps: bool,
    /// Sort of every table with a clickable header.
    pub(crate) sorts: crate::app_inputs::Sorts,
    pub(crate) project_sizes: crate::project_sizes::ProjectSizes,
    pub(crate) ai_group: AiGroup,
    pub(crate) collapsed_ai_groups: HashSet<String>,
    pub(crate) expanded_history: HashSet<String>,
    pub(crate) expanded_sessions: HashSet<String>,
    pub(crate) selected_explorer: HashSet<PathBuf>,
    pub(crate) native_cleanup: crate::native_cleanup::NativeCleanup,
    pub(crate) disk_actions: crate::disk_actions::DiskActions,
    pub(crate) expanded_explorer: HashSet<String>,
    /// Folder at the centre of the map and at the root of the All list.
    pub(crate) explorer_folder: Option<PathBuf>,
    pub(crate) history: HistoryStore,
    pub(crate) history_board: crate::screens::HistoryBoard,
    pub(crate) inventory: Option<InventoryReport>,
    pub(crate) inventory_error: Option<String>,
    pub(crate) scan_history: crate::scan_history::ScanHistory,
    pub(crate) inventory_at: Option<u64>,
    pub(crate) inventory_cached: bool,
    pub(crate) disk_history_filter: String,
    pub(crate) disk_history_selected: Option<(crate::scan_history::Source, PathBuf)>,
    pub(crate) scan_root: String,
    pub(crate) locations: UserLocations,
    pub(crate) confirm_terminate: bool,
    pub(crate) pending_stop: Option<PendingTermination>,
    pub(crate) observation: ObservationTracker,
    pub(crate) confirm_force: bool,
    pub(crate) pending_force: Option<Vec<ProcessKey>>,
    pub(crate) action_message: Option<String>,
    pub(crate) review: Vec<ReviewRow>,
    pub(crate) last_receipt: Option<Receipt>,
    pub(crate) last_cleanup_summary: Option<String>,
    /// Text boxes of the free-this-much planners.
    pub(crate) targets: crate::app_inputs::Targets,
    pub(crate) planned_keys: HashSet<ProcessKey>,
    pub(crate) helper_keys: HashSet<ProcessKey>,
    pub(crate) confirm_planned: bool,
    pub(crate) confirm_helpers: bool,
    pub(crate) browser: BrowserUi,
    pub(crate) startup: crate::screens::StartupUi,
    pub(crate) services: crate::screens::ServicesUi,
    pub(crate) current_project: Option<ProjectId>,
    pub(crate) project_roots: Vec<PathBuf>,
    pub(crate) last_busy: HashMap<ProcessKey, SystemTime>,
    pub(crate) volumes: Vec<(PathBuf, u64, u64)>,
    /// Timer and worker that keep `volumes` current.
    pub(crate) volumes_live: crate::volumes_live::VolumesLive,
    /// Overview metric modals.
    pub(crate) vitals: crate::vitals::Vitals,
    /// One cadence table for both metric recorders.
    pub(crate) gate: crate::metrics_gate::Gate,
    pub(crate) scanning: bool,
    pub(crate) scan_entries: u64,
    pub(crate) scan_bytes: u64,
    pub(crate) scan_hint: String,
    pub(crate) ai_offers: Option<Vec<AiOffer>>,
    pub(crate) ai_listing: bool,
    pub(crate) prefs: Prefs,
    pub(crate) folder_access: crate::folder_access::FolderAccess,
    pub(crate) hidden: bool,
    pub(crate) hid_at: Instant,
    pub(crate) tray: Option<TrayIconHandle>,
    pub(crate) force_quit: bool,
    start_hidden: bool,
    pub(crate) scan_rx: Option<Receiver<ScanMsg>>,
    pub(crate) rebuild_rx: Option<Receiver<RebuildMsg>>,
    /// Set while a walk runs: raising it stops the walk.
    pub(crate) scan_stop: Option<std::sync::Arc<std::sync::atomic::AtomicBool>>,
    pub(crate) apply_rx: Option<Receiver<(String, Receipt)>>,
    pub(crate) ai_rx: Option<Receiver<Result<Vec<AiOffer>, String>>>,
    pub(crate) advisory: crate::screens::AdvisoryState,
    pub(crate) vault: crate::screens::VaultScreen,
    pub(crate) quick_fill: crate::quick_fill::QuickFill,
    pub(crate) inspect: crate::inspect::Inspect,
    pub(crate) net: crate::netview::NetScreen,
    pub(crate) watch: crate::watch::Watch,
    pub(crate) settings_view: crate::top_tabs::SettingsView,
    pub(crate) disks: crate::disks::DisksScreen,
    /// Drive Sync, key drives and lock on removal.
    pub(crate) drives: crate::drives::Drives,
    /// The tray panel.
    #[allow(dead_code)] // Read by the tray panel (package C).
    pub(crate) tray_panel: crate::tray_panel::TrayPanel,
    /// Vault tab showing.
    pub(crate) vault_view: crate::top_tabs::VaultView,
    /// The parts of the tray tooltip.
    pub(crate) tray_parts: crate::app_tray_parts::TrayParts,
    /// The main window's HWND (Windows), set on the first frame.
    pub(crate) main_hwnd: Option<isize>,
    pub(crate) rewind: crate::rewind::Rewind,
}

impl SweepLoomApp {
    /// Construct and take the first process sample.
    pub fn new(cc: &eframe::CreationContext<'_>, start_hidden: bool) -> Self {
        let locations = crate::edition::locations();
        // Grants must be live before the first discovery below.
        let folder_access =
            crate::folder_access::FolderAccess::load(locations.app_data.join("folder-access.json"));
        let prefs = Prefs::load(&locations.app_config.join("prefs.json"));
        let scan_history =
            crate::scan_history::ScanHistory::load(locations.app_data.join("scan-history.json"));
        let saved = scan_history.scans().last().cloned();
        let cached_projects = scan_history.projects().to_vec();
        let cached_sizes = crate::project_sizes::ProjectSizes::restore(&scan_history);
        theme::apply(&cc.egui_ctx, prefs.theme, prefs.ui_scale);
        tray::install_wake(cc.egui_ctx.clone());
        crate::edition::prepare_sampler();
        let mut sampler = ProcessSampler::new();
        let (snapshot, sessions) = live::sample_with(&mut sampler, &locations);
        let mut app = build::build(build::Boot {
            sampler,
            snapshot,
            sessions,
            saved,
            cached_projects,
            scan_history,
            locations,
            prefs,
            folder_access,
            start_hidden,
        });
        live::stamp_first(&mut app);
        // A launch-time review walks every git tree and pegs the machine on
        // Sessions and Overview. Cleanup starts that walk the first time it opens.
        app.project_sizes = cached_sizes;
        startup::request_initial_frame(&cc.egui_ctx);
        app
    }
}

impl eframe::App for SweepLoomApp {
    fn on_exit(&mut self, _gl: Option<&eframe::glow::Context>) {
        self.poll_native();
        let _ = self.poll_disk(false);
        self.project_sizes
            .poll(&[], 0, &egui::Context::default(), &mut self.scan_history);
        self.scan_history.flush();
        self.watch.flush();
        crate::disks::on_exit(self);
        crate::app_metrics::on_exit(self);
        if self.prefs.vault.vault_lock_on_quit {
            self.vault.lock_now(crate::screens::LockReason::Quit);
        }
        self.rewind.stop();
    }

    fn update(&mut self, ctx: &egui::Context, frame: &mut eframe::Frame) {
        if self.main_hwnd.is_none() {
            self.main_hwnd = crate::app_hwnd::hwnd_of(frame);
        }
        self.scan_history.poll_save();
        self.ensure_tray();
        if self.start_hidden {
            self.start_hidden = false;
            self.enter_background(ctx);
        }
        crate::rewind::subscribe_power(self);
        self.drives.frame(ctx, &self.prefs);
        if self.drives.take_stripped() > 0 {
            self.offer_key_rotation();
        }
        crate::rewind::poll_power(self);
        self.handle_tray(ctx);
        let signals = self.drives.take_vault_events();
        self.vault.tick(ctx, &self.prefs, signals);
        // Before the hidden early return: the hotkey works with the window hidden.
        self.quick_fill_frame(ctx);
        crate::tray_panel::frame(self, ctx);
        if self.stay_background(ctx) {
            self.poll_live(ctx);
            self.poll_native();
            let _ = self.poll_disk(true);
            return;
        }
        crate::app_window_fit::ensure(ctx);
        apply_theme(ctx, self.prefs.theme, self.prefs.ui_scale);
        self.run_frame(ctx);
    }
}

impl SweepLoomApp {
    /// Everything one visible frame does after the theme is set. Nothing in it starts a disk
    /// walk: it draws, and drains the jobs the user started. A test runs it frame after frame.
    pub(crate) fn run_frame(&mut self, ctx: &egui::Context) {
        self.refresh_live(ctx);
        crate::disks::tick(self, ctx);
        crate::app_metrics::tick(self, ctx);
        crate::rewind::frame(self, ctx);
        let focused = ctx.input(|input| input.viewport().focused.unwrap_or(true));
        self.watch.tick(
            Some(ctx),
            SystemTime::now(),
            crate::watch::TickGate {
                visible: true,
                focused,
                inspector_open: self.inspect.is_open(),
            },
        );
        ctx.request_repaint_after(self.frame_interval());
        if self.nav == Nav::Projects {
            self.native_cleanup.show_projects();
            self.nav = Nav::Cleanup;
        }
        // Nothing walks the disk on its own: the cached sizes are only drained and flushed.
        let batch = self.prefs.power.measure_batch();
        self.project_sizes
            .poll(&[], batch, ctx, &mut self.scan_history);
        chrome::draw(ctx, self);
        self.disk_dialog(ctx);
        self.native_dialog(ctx);
        self.poll_native();
        self.poll_trash();
        self.poll_delete(ctx);
        let _ = self.poll_disk(true);
        self.poll_folder_access();
    }
}

/// Fonts and the palette are installed once per theme. Replacing the style
/// every frame rebuilds text layout and makes a scrolling table hitch.
fn apply_theme(ctx: &egui::Context, mode: crate::prefs::ThemeMode, scale: f32) {
    let key = (mode, scale.to_bits(), ctx.system_theme());
    let id = egui::Id::new("sweeploom-theme-key");
    let same = ctx.data(|data| {
        data.get_temp::<(crate::prefs::ThemeMode, u32, Option<egui::Theme>)>(id) == Some(key)
    });
    if same {
        return;
    }
    ctx.data_mut(|data| data.insert_temp(id, key));
    theme::apply(ctx, mode, scale);
}
