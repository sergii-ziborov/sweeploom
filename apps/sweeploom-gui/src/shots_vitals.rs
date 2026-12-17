//! Shots of the Overview metric modals (addendum section 12, plus one shot per detail tab). Owner:
//! package O. Every setup needs `SWEEPLOOM_SHOTS_FAKE=vitals` (`vitals::inject_fake`: the fake host
//! with seven days of history) and sets `picks.skip` without it. GPU shots also skip in the App
//! Store edition, which has no GPU modal.

use eframe::egui;
use sweeploom_hostperf::Pressure;

use super::setup::largest_session;
use super::{ShotSpec, TourPicks, shot, sized};
use crate::app::SweepLoomApp;
use crate::inspect::{InspectTab, Subject};
use crate::nav::Nav;
use crate::vitals::{Focus, Range, Tab, Vital};

/// The smallest window the app allows.
const MIN: (f32, f32) = (880.0, 600.0);

/// Put the fake host in place and open `vital` on `tab`; false when the shot must be skipped.
fn open(
    app: &mut SweepLoomApp,
    picks: &mut TourPicks,
    vital: Vital,
    tab: Option<Tab>,
    focus: Focus,
) -> bool {
    let store_hides = crate::edition::STORE && matches!(vital, Vital::Gpu | Vital::Idle);
    if !picks.fake.vitals || store_hides {
        picks.skip = true;
        return false;
    }
    crate::vitals::inject_fake(app);
    app.nav = Nav::Overview;
    app.vitals.open(vital, tab, focus, None, Nav::Overview);
    true
}

fn overview(app: &mut SweepLoomApp, _: &egui::Context, picks: &mut TourPicks) {
    if !picks.fake.vitals {
        picks.skip = true;
        return;
    }
    crate::vitals::inject_fake(app);
    app.nav = Nav::Overview;
}

macro_rules! modal_setup {
    ($name:ident, $vital:expr, $tab:expr) => {
        fn $name(app: &mut SweepLoomApp, _: &egui::Context, picks: &mut TourPicks) {
            open(app, picks, $vital, $tab, Focus::None);
        }
    };
}
modal_setup!(cpu_first, Vital::Cpu, None);
modal_setup!(cpu_details, Vital::Cpu, Some(Tab::Details));
modal_setup!(memory_first, Vital::Memory, None);
modal_setup!(memory_parts, Vital::Memory, Some(Tab::Composition));
modal_setup!(memory_hw, Vital::Memory, Some(Tab::Hardware));
modal_setup!(disk_first, Vital::Disk, None);
modal_setup!(disk_activity, Vital::Disk, Some(Tab::Activity));
modal_setup!(disk_places, Vital::Disk, Some(Tab::Locations));
modal_setup!(network_adapters, Vital::Network, Some(Tab::Adapters));
modal_setup!(network_apps, Vital::Network, Some(Tab::Apps));
modal_setup!(gpu_first, Vital::Gpu, None);
modal_setup!(gpu_engines, Vital::Gpu, Some(Tab::Engines));
modal_setup!(gpu_apps, Vital::Gpu, Some(Tab::Apps));
modal_setup!(gpu_npu, Vital::Gpu, Some(Tab::Npu));
modal_setup!(idle, Vital::Idle, None);

/// GPU > Overview (the device strip lists the stopped card) on the fake host with problems; skipped without \SWEEPLOOM_SHOTS_FAKE=gpu-problems\.
fn gpu_problems(app: &mut SweepLoomApp, _: &egui::Context, picks: &mut TourPicks) {
    if !picks.fake.gpu_problems || crate::edition::STORE {
        picks.skip = true;
        return;
    }
    crate::vitals::inject_fake_gpu_problems(app);
    app.nav = Nav::Overview;
    app.vitals
        .open(Vital::Gpu, None, Focus::None, None, Nav::Overview);
}

fn cpu_day(app: &mut SweepLoomApp, _: &egui::Context, picks: &mut TourPicks) {
    if open(app, picks, Vital::Cpu, None, Focus::None) {
        app.vitals.set_range(Range::Day);
    }
}

fn cpu_cores(app: &mut SweepLoomApp, _: &egui::Context, picks: &mut TourPicks) {
    open(app, picks, Vital::Cpu, Some(Tab::Cores), Focus::Core(3));
}

/// CPU › Apps with the Inspector over it, on the busiest process.
fn cpu_apps(app: &mut SweepLoomApp, _: &egui::Context, picks: &mut TourPicks) {
    if !open(app, picks, Vital::Cpu, Some(Tab::Apps), Focus::None) {
        return;
    }
    let busiest = app.snapshot.as_ref().and_then(|s| {
        s.processes
            .iter()
            .max_by(|a, b| a.cpu_percent.total_cmp(&b.cpu_percent))
            .map(|p| p.key)
    });
    match busiest {
        Some(key) => app
            .inspect
            .open_over(Subject::Process(key), InspectTab::Overview, None),
        None => picks.skip = true,
    }
}

fn memory_elevated(app: &mut SweepLoomApp, _: &egui::Context, picks: &mut TourPicks) {
    if open(app, picks, Vital::Memory, None, Focus::None) {
        app.vitals.fake_pressure(
            Pressure::Elevated,
            "Under 20 % of memory is available (18 % now).",
        );
    }
}

fn memory_apps(app: &mut SweepLoomApp, _: &egui::Context, picks: &mut TourPicks) {
    let focus = largest_session(app, picks).map_or(Focus::None, Focus::Session);
    open(app, picks, Vital::Memory, Some(Tab::Apps), focus);
}

fn disk_reclaim(app: &mut SweepLoomApp, _: &egui::Context, picks: &mut TourPicks) {
    let first = app.review.first().map(|r| r.candidate.path.clone());
    let focus = first.map_or(Focus::None, Focus::Path);
    open(app, picks, Vital::Disk, Some(Tab::Reclaim), focus);
}

fn network_week(app: &mut SweepLoomApp, _: &egui::Context, picks: &mut TourPicks) {
    if open(app, picks, Vital::Network, None, Focus::None) {
        app.vitals.set_range(Range::Week);
    }
}

/// Metric modal shots, in tour order.
pub(super) fn list() -> Vec<ShotSpec> {
    let o = Nav::Overview;
    vec![
        shot("overview-tiles", o, overview, 3, true),
        sized(shot("overview-min", o, overview, 3, true), MIN.0, MIN.1),
        sized(shot("overview-wide", o, overview, 3, true), 1400.0, 900.0),
        shot("vitals-cpu", o, cpu_day, 3, true),
        shot("vitals-cpu-cores", o, cpu_cores, 3, true),
        shot("vitals-cpu-details", o, cpu_details, 3, true),
        shot("vitals-cpu-apps", o, cpu_apps, 3, false),
        sized(shot("vitals-cpu-min", o, cpu_first, 3, true), MIN.0, MIN.1),
        shot("vitals-memory", o, memory_elevated, 3, true),
        shot("vitals-memory-composition", o, memory_parts, 3, true),
        shot("vitals-memory-apps", o, memory_apps, 3, true),
        shot("vitals-memory-hardware", o, memory_hw, 3, true),
        sized(
            shot("vitals-memory-min", o, memory_first, 3, true),
            MIN.0,
            MIN.1,
        ),
        shot("vitals-disk", o, disk_first, 3, true),
        shot("vitals-disk-activity", o, disk_activity, 3, false),
        shot("vitals-disk-places", o, disk_places, 3, true),
        shot("vitals-disk-reclaim", o, disk_reclaim, 3, true),
        sized(
            shot("vitals-disk-min", o, disk_first, 3, true),
            MIN.0,
            MIN.1,
        ),
        shot("vitals-network", o, network_week, 3, true),
        shot("vitals-network-adapters", o, network_adapters, 3, true),
        shot("vitals-network-apps", o, network_apps, 3, false),
        shot("vitals-gpu", o, gpu_first, 3, false),
        shot("vitals-gpu-engines", o, gpu_engines, 3, true),
        shot("vitals-gpu-apps", o, gpu_apps, 3, true),
        shot("vitals-gpu-npu", o, gpu_npu, 3, true),
        shot("vitals-gpu-problems", o, gpu_problems, 3, true),
        shot("vitals-idle", o, idle, 3, false),
    ]
}
