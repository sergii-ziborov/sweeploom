//! CPU › Details: where the time goes (user, kernel, interrupts, DPC), clocks and throttling, the
//! scheduler, the processor itself and its caches. Every value explains itself in one line.

use eframe::egui;
use sweeploom_hostperf::{CacheKind, CpuExtra, CpuStatic, Throttle};

use super::kit::{self, Fact, GAP, fact, group};
use crate::app::SweepLoomApp;
use crate::theme::{self, Tone};
use crate::widgets::{self, Segment};

fn split_bar(ui: &mut egui::Ui, cpu: &CpuExtra) {
    let parts = [
        ("User (apps)", cpu.user_pct, 0),
        ("Kernel (OS)", cpu.kernel_pct, 1),
        ("Interrupts", cpu.interrupt_pct, 2),
        ("DPC", cpu.dpc_pct, 3),
    ];
    let busy: f32 = parts.iter().filter_map(|p| p.1).sum();
    let idle = (100.0 - busy).max(0.0);
    let mut segments: Vec<Segment> = parts
        .iter()
        .filter_map(|(label, v, i)| {
            v.map(|v| Segment {
                label: (*label).into(),
                value: f64::from(v),
                detail: format!("{v:.1} %"),
                color: theme::series(ui, *i),
            })
        })
        .collect();
    segments.push(Segment {
        label: "Idle".into(),
        value: f64::from(idle),
        detail: format!("{idle:.1} %"),
        color: theme::inset(ui),
    });
    widgets::segment_bar(ui, &segments, 12.0);
    ui.add_space(4.0);
    widgets::legend_line(ui, &segments);
    ui.add_space(GAP);
}

fn opt(v: Option<u32>) -> String {
    v.map_or("—".to_owned(), |v| kit::group_digits(u64::from(v)))
}

fn time_facts(rows: &mut Vec<Fact>, cpu: &CpuExtra) {
    rows.extend([
        group("Where the time goes"),
        fact("Total load", kit::pct(cpu.total_pct), "Share of all logical processors that were busy in the last interval."),
        fact("User (apps)", kit::pct(cpu.user_pct), "Time running application code."),
        fact("Kernel (OS)", kit::pct(cpu.kernel_pct), "Time inside the operating system: file system, memory manager, drivers."),
        fact("Interrupts", kit::pct(cpu.interrupt_pct), "Time answering hardware interrupts. High values point at a driver or device."),
        fact("DPC", kit::pct(cpu.dpc_pct), "Deferred work queued by drivers. Sustained values above a few percent cause audio and input stutter."),
    ]);
}

fn clock_facts(rows: &mut Vec<Fact>, cpu: &CpuExtra) {
    let (verdict, tone) = match cpu.throttle {
        Some(Throttle::Throttled) => ("Throttled", Tone::Warn),
        Some(Throttle::Limited) => ("Limited by power or heat", Tone::Caution),
        Some(Throttle::None) => ("Not throttled", Tone::Ok),
        None => ("Unknown", Tone::Neutral),
    };
    rows.extend([
        group("Clock and throttling"),
        fact(
            "Clock now",
            kit::ghz(cpu.clock_mhz),
            "Average effective frequency across cores right now.",
        ),
        fact(
            "Base clock",
            kit::ghz(cpu.base_mhz),
            "The rated frequency the processor is sold at.",
        ),
        fact(
            "Highest allowed",
            kit::ghz(cpu.max_mhz),
            "The fastest clock the processor may reach (turbo).",
        ),
        fact(
            "Allowed now",
            kit::ghz(cpu.limit_mhz),
            "What power and thermal limits currently allow.",
        ),
        fact(
            "Performance",
            kit::pct(cpu.perf_pct),
            "Clock as a share of base. Above 100 % is turbo.",
        ),
        Fact {
            tone,
            ..fact(
                "Verdict",
                verdict,
                "Throttled: busy but well below base clock. Limited: the firmware caps the clock.",
            )
        },
        fact(
            "Power plan",
            cpu.power_plan.clone().unwrap_or_else(|| "—".into()),
            "The active power scheme; power saving plans lower clocks and park cores.",
        ),
        fact(
            "Parked cores",
            format!("{} of {}", cpu.parked(), cpu.cores.len()),
            "Cores the power manager put to sleep because there is not enough work.",
        ),
        fact(
            "Temperature",
            cpu.temp_c.map_or("—".into(), |t| format!("{t:.0} °C")),
            "Package temperature where the OS exposes it (Linux sensors).",
        ),
    ]);
}

fn scheduler_facts(rows: &mut Vec<Fact>, cpu: &CpuExtra, logical: u32) {
    let queue_tone = match (cpu.queue_len, logical) {
        (Some(q), l) if l > 0 && q > 2 * l => Tone::Warn,
        _ => Tone::Neutral,
    };
    rows.extend([
        group("Scheduler"),
        Fact {
            tone: queue_tone,
            ..fact("Run queue", opt(cpu.queue_len), "Threads ready to run but waiting for a core. Above twice the core count means CPU-bound.")
        },
        fact("Context switches", kit::per_s(cpu.ctx_switches_ps), "How often cores switch between threads."),
        fact("Interrupts", kit::per_s(cpu.interrupts_ps), "Hardware interrupts handled per second."),
        fact("System calls", kit::per_s(cpu.syscalls_ps), "Requests programs make to the OS per second."),
        fact("Processes", opt(cpu.processes), "Programs running now."),
        fact("Threads", opt(cpu.threads), "Threads across all processes."),
        fact("Handles", opt(cpu.handles), "Open OS objects: files, registry keys, events, sockets."),
        fact("Uptime", cpu.uptime_s.map_or("—".into(), kit::span), "Time since the last boot. Restarting clears leaks."),
    ]);
}

fn processor_facts(rows: &mut Vec<Fact>, info: &CpuStatic) {
    let hybrid = match (info.performance_cores, info.efficiency_cores) {
        (Some(p), Some(e)) => format!("{p} P + {e} E"),
        _ => "uniform".into(),
    };
    rows.extend([
        group("Processor"),
        fact(
            "Model",
            info.model.clone(),
            "The processor as the firmware names it.",
        ),
        fact(
            "Vendor · architecture",
            format!(
                "{} · {}",
                info.vendor.clone().unwrap_or_default(),
                info.arch
            ),
            "Who made it and its instruction set.",
        ),
        fact(
            "Sockets · cores · threads",
            format!(
                "{} · {} · {}",
                info.packages, info.physical_cores, info.logical_cores
            ),
            "Physical chips, physical cores, and logical processors (with SMT).",
        ),
        fact(
            "Performance / efficiency",
            hybrid,
            "Hybrid chips mix fast P-cores with frugal E-cores.",
        ),
        fact(
            "NUMA nodes",
            opt(info.numa_nodes),
            "Memory domains; more than one means some memory is farther from some cores.",
        ),
    ]);
    for cache in &info.caches {
        let kind = match cache.kind {
            CacheKind::Data => " data",
            CacheKind::Instruction => " instruction",
            CacheKind::Unified => "",
        };
        let shape = match (cache.ways, cache.line_bytes) {
            (Some(w), Some(l)) => format!(" · {w}-way, {l} B lines"),
            _ => String::new(),
        };
        rows.push(fact(
            format!("L{}{kind} cache", cache.level),
            format!("{} × {} KB{shape}", cache.count, cache.size_kib),
            "On-chip memory that keeps recent data close to the cores. A bigger L3 helps large working sets.",
        ));
    }
}

/// Every fact the Details tab lists, in order.
pub(super) fn rows(cpu: &CpuExtra, info: &CpuStatic) -> Vec<Fact> {
    let mut rows = Vec::new();
    time_facts(&mut rows, cpu);
    clock_facts(&mut rows, cpu);
    scheduler_facts(&mut rows, cpu, info.logical_cores);
    processor_facts(&mut rows, info);
    rows
}

pub(super) fn details(app: &mut SweepLoomApp, ui: &mut egui::Ui) {
    let Some(now) = app.vitals.latest() else {
        kit::empty(ui, "Collecting the first reading…");
        return;
    };
    let (cpu, info) = (now.reading.cpu.clone(), now.info.cpu.clone());
    split_bar(ui, &cpu);
    kit::facts(ui, "vitals-cpu-details", &rows(&cpu, &info));
}
