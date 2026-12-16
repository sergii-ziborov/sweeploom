//! Contract tests of the metric modals (M0).

use super::*;
use crate::app::{for_layout_tests, for_tests};

#[test]
fn every_modal_has_its_tabs_and_the_detail_tabs_exist() {
    let labels = |vital: Vital| {
        vital
            .tabs()
            .iter()
            .map(|tab| tab.label())
            .collect::<Vec<_>>()
    };
    assert_eq!(labels(Vital::Cpu), ["Overview", "Cores", "Details", "Apps"]);
    assert_eq!(
        labels(Vital::Memory),
        ["Overview", "Composition", "Apps", "Hardware"]
    );
    assert_eq!(
        labels(Vital::Disk),
        ["Volumes", "Activity", "Locations", "Reclaim"]
    );
    assert_eq!(labels(Vital::Network), ["Overview", "Adapters", "Apps"]);
    assert_eq!(labels(Vital::Gpu), ["Overview", "Engines", "Apps"]);
    let with_npu: Vec<_> = Vital::Gpu
        .tabs_on(true)
        .iter()
        .map(|tab| tab.label())
        .collect();
    assert_eq!(with_npu, ["Overview", "Engines", "Apps", "NPU"]);
    for vital in Vital::ALL.into_iter().filter(|v| *v != Vital::Gpu) {
        assert_eq!(vital.tabs_on(true), vital.tabs(), "{vital:?}");
    }
    assert!(Vital::Idle.tabs().is_empty());
    assert_eq!(Vital::Disk.first_tab(), Tab::Volumes);
    assert_eq!(Vital::Idle.first_tab(), Tab::Overview);
    assert_eq!(Vital::ALL.len(), 6);
    for vital in Vital::ALL {
        let mut seen = std::collections::HashSet::new();
        assert!(
            vital.tabs().iter().all(|tab| seen.insert(*tab)),
            "{vital:?} lists a tab twice"
        );
    }
}

#[test]
fn opening_picks_a_valid_tab_and_closes_when_the_screen_moves() {
    let mut app = for_tests();
    app.nav = Nav::Overview;
    app.vitals.open(
        Vital::Cpu,
        Some(Tab::Details),
        Focus::Core(3),
        None,
        Nav::Overview,
    );
    assert_eq!(app.vitals.current(), Some((Vital::Cpu, Tab::Details)));
    assert_eq!(app.vitals.focus(), Some(&Focus::Core(3)));
    assert!(app.vitals.wants_live() && is_open(&app));
    app.vitals.set_tab(Tab::Volumes);
    assert_eq!(
        app.vitals.current(),
        Some((Vital::Cpu, Tab::Details)),
        "a tab the modal does not have is refused"
    );
    app.vitals.open(
        Vital::Memory,
        Some(Tab::Cores),
        Focus::None,
        None,
        Nav::Overview,
    );
    assert_eq!(app.vitals.current(), Some((Vital::Memory, Tab::Overview)));
    let ctx = egui::Context::default();
    tick(&mut app, &ctx);
    assert!(app.vitals.is_open());
    app.nav = Nav::Sessions;
    tick(&mut app, &ctx);
    assert!(
        !app.vitals.is_open(),
        "the modal follows the screen it was opened on"
    );
}

#[test]
fn go_closes_the_modal() {
    let mut app = for_tests();
    app.vitals
        .open(Vital::Disk, None, Focus::None, None, Nav::Overview);
    app.go(crate::nav::Dest::Screen(Nav::Cleanup));
    assert!(!app.vitals.is_open());
}

#[test]
fn the_fake_host_is_wide_enough_for_every_detail_tab() {
    let vitals = Vitals::for_tests();
    let now = vitals.latest().expect("a reading is in place");
    let cpu = &now.reading.cpu;
    assert!(
        cpu.user_pct.is_some()
            && cpu.kernel_pct.is_some()
            && cpu.interrupt_pct.is_some()
            && cpu.dpc_pct.is_some()
    );
    assert!(
        cpu.clock_mhz.is_some()
            && cpu.base_mhz.is_some()
            && cpu.throttle.is_some()
            && cpu.queue_len.is_some()
    );
    assert!(cpu.ctx_switches_ps.is_some() && cpu.interrupts_ps.is_some());
    assert!(
        cpu.processes.is_some()
            && cpu.threads.is_some()
            && cpu.handles.is_some()
            && cpu.uptime_s.is_some()
    );
    assert!(cpu.power_plan.is_some() && cpu.cores.len() == 16);
    assert!(
        now.info.cpu.model.contains("Fake")
            && now.info.cpu.cache_total_kib(3) > 0
            && now.info.cpu.numa_nodes.is_some()
    );
    let mem = &now.reading.mem;
    assert!(
        mem.modified.is_some()
            && mem.standby.is_some()
            && mem.free.is_some()
            && mem.zeroed.is_some()
    );
    assert!(mem.compressed.is_some() && mem.hardware_reserved.is_some() && mem.cached.is_some());
    assert!(
        mem.commit_used.is_some()
            && mem.commit_limit.is_some()
            && mem.paged_pool.is_some()
            && mem.nonpaged_pool.is_some()
    );
    assert!(!mem.page_files.is_empty() && mem.faults_ps.is_some() && mem.page_faults_ps.is_some());
    assert!(now.info.ram.slots_total.is_some() && now.info.ram.speed_mts().is_some());
    assert!(
        now.proc_mem
            .iter()
            .all(|p| p.private_bytes.is_some() && p.commit.is_some())
    );
    assert_eq!(now.adapters.len(), 2);
    assert!(
        now.adapters[0]
            .wifi
            .as_ref()
            .is_some_and(|w| w.ssid.is_some() && w.channel.is_some() && w.band.is_some())
    );
    let gpu = now.reading.gpu.as_ref().expect("two readings, so a GPU");
    assert_eq!(gpu.adapters.len(), 2);
    assert_eq!(vitals.extra.adapters.len(), 2);
    assert!(
        vitals
            .extra
            .adapters
            .values()
            .all(|l| !l.is_empty() && l.len() <= 60)
    );
    assert!(vitals.npu_line().is_some_and(|l| l.len() <= 60));
    assert!(vitals.npu_present() && gpu.npu.is_some());
    assert!(!vitals.extra.engines.contains_key("Neural"));
    assert_eq!(Vital::Gpu.tabs_on(true).len(), 4);
    assert_eq!(Vital::Gpu.tabs_on(false), Vital::Gpu.tabs());
    assert_eq!(
        Vital::Gpu.tabs_on(true).last().map(|t| t.label()),
        Some("NPU")
    );
    assert!(
        gpu.per_pid
            .iter()
            .all(|p| p.dedicated.is_some() && !p.engines.is_empty())
    );
    assert!(vitals.gpu_present() && now.rx_bps > 0.0 && now.tx_bps > 0.0);
    assert_eq!(
        (
            now.net_spark.len(),
            now.gpu_spark.len(),
            now.cpu_spark.len()
        ),
        (60, 60, 60)
    );
}

#[test]
fn drawing_every_modal_in_a_layout_app_starts_no_thread() {
    let mut app = for_layout_tests();
    app.nav = Nav::Overview;
    let ctx = egui::Context::default();
    for vital in Vital::ALL {
        for tab in vital
            .tabs_on(true)
            .iter()
            .copied()
            .chain([vital.first_tab()])
        {
            app.vitals
                .open(vital, Some(tab), Focus::None, None, Nav::Overview);
            let _ = ctx.run(egui::RawInput::default(), |ctx| {
                egui::CentralPanel::default().show(ctx, |_| {});
                show(ctx, &mut app);
            });
            assert!(app.vitals.is_open());
        }
    }
    assert!(!app.vitals.is_sampling());
    assert_eq!(app.gate.waiters(), 0);
}
