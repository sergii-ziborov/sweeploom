//! The facts of GPU â€º Engines: a block per graphics adapter (load, memory, driver, problems,
//! engines, busiest processes), then the devices that do not work. The devices are in gpu_devices.

use std::collections::HashMap;

use sweeploom_core::ProcessKey;
use sweeploom_hostperf::{AdapterKind, GpuAdapter, GpuNow, MemPool};

use super::gpu_devices::{Device, device_name, devices, driver_sub, issues_of, kind_word};
use super::gpu_issues::IssueLine;
use super::kit::{self, Fact, fact, fact_text, group};
use crate::app::SweepLoomApp;
use crate::format::format_bytes;
use crate::theme::Tone;

/// Name of each process id, from the latest snapshot.
pub(super) type Names = HashMap<u32, (ProcessKey, String)>;

/// What the Driver row explains under its version: the month and the brand.
fn driver_help(d: &sweeploom_hostperf::DriverInfo) -> String {
    let sub = driver_sub(d);
    if sub.is_empty() {
        "Driver version.".to_owned()
    } else {
        sub
    }
}

fn pool_facts(rows: &mut Vec<Fact>, a: &GpuAdapter) {
    let mem = a.memory();
    let full = mem
        .used
        .zip(mem.total)
        .is_some_and(|(u, t)| t > 0 && u.saturating_mul(10) >= t.saturating_mul(9));
    let tone = if full { Tone::Caution } else { Tone::Neutral };
    let used_of = format!(
        "{} of {}",
        kit::bytes(Some(mem.used.unwrap_or(0))),
        kit::bytes(mem.total)
    );
    let help = match mem.pool {
        MemPool::Shared => {
            "Shared memory: system RAM this adapter borrows. It has little of its own."
        }
        MemPool::Dedicated => {
            "Video memory (VRAM) on the card; the pool that counts for this adapter."
        }
    };
    rows.push(Fact {
        tone,
        ..fact("Memory", used_of, help)
    });
    match (mem.pool, mem.reserved) {
        (MemPool::Shared, Some(reserved)) => rows.push(fact(
            "Set aside at boot",
            kit::bytes(Some(reserved)),
            "The slice of memory reserved for this adapter when the PC starts.",
        )),
        (MemPool::Dedicated, _) => rows.push(fact(
            "Shared memory",
            format!(
                "{} of {}",
                kit::bytes(Some(a.shared_used.unwrap_or(0))),
                kit::bytes(a.shared_total)
            ),
            "System RAM this card may also use when its own memory is full.",
        )),
        (MemPool::Shared, None) => {}
    }
}

fn issue_facts(rows: &mut Vec<Fact>, lines: &[IssueLine]) {
    for l in lines {
        rows.push(fact_text("Problem", &l.short, l.text.clone(), l.tone));
    }
}

fn process_facts(rows: &mut Vec<Fact>, a: &GpuAdapter, names: &Names) {
    for p in a.procs.iter().take(3) {
        let who = names
            .get(&p.pid)
            .map_or_else(|| format!("PID {}", p.pid), |(_, n)| n.clone());
        let mem = p.dedicated.unwrap_or(0) + p.shared.unwrap_or(0);
        rows.push(fact(
            format!("Process \u{b7} {who}"),
            format!("{:.1} % \u{b7} {}", p.total_pct, format_bytes(mem)),
            "One of the busiest processes on this adapter: load, then memory it holds.",
        ));
    }
}

fn adapter_facts(
    rows: &mut Vec<Fact>,
    i: usize,
    d: &Device<'_>,
    lines: &[IssueLine],
    names: &Names,
) {
    let a = d.a;
    rows.push(group(&format!(
        "GPU {i} \u{b7} {} \u{b7} {}",
        a.short_name(),
        kind_word(d)
    )));
    rows.push(fact(
        "Load",
        format!("{:.1} %", a.total_pct),
        "Busiest engine type of this adapter.",
    ));
    pool_facts(rows, a);
    rows.push(fact_text(
        "Driver",
        a.driver
            .version
            .clone()
            .unwrap_or_else(|| "\u{2014}".into()),
        driver_help(&a.driver),
        Tone::Neutral,
    ));
    issue_facts(rows, lines);
    for e in &a.engines {
        rows.push(Fact {
            tone: if e.pct >= 90.0 {
                Tone::Warn
            } else {
                Tone::Neutral
            },
            ..fact(
                format!("\u{b7} {}", e.kind),
                format!("{:.1} %", e.pct),
                "Load of one engine type, summed over every process using it.",
            )
        });
    }
    process_facts(rows, a, names);
    rows.push(fact(
        "Adapter id",
        a.luid.clone(),
        "The locally unique id Windows gives this adapter.",
    ));
}

fn offline_facts(rows: &mut Vec<Fact>, d: &Device<'_>, lines: &[IssueLine]) {
    rows.push(group(&format!("{} \u{b7} not working", device_name(d))));
    issue_facts(rows, lines);
    rows.push(fact_text(
        "Driver",
        d.a.driver
            .version
            .clone()
            .unwrap_or_else(|| "\u{2014}".into()),
        driver_help(&d.a.driver),
        Tone::Neutral,
    ));
    if let Some(id) = &d.a.pnp_id {
        rows.push(fact(
            "Device id",
            id.clone(),
            "The Plug and Play id Device Manager shows for this device.",
        ));
    }
}

/// Every fact of the Engines tab: a block per graphics adapter, then the devices that do not work.
pub(super) fn engine_rows(app: &SweepLoomApp, g: &GpuNow, names: &Names) -> Vec<Fact> {
    let mut rows = Vec::new();
    let mut i = 0;
    for d in devices(g)
        .iter()
        .filter(|d| d.offline || d.a.kind != AdapterKind::Npu)
    {
        let lines = issues_of(app, d);
        if d.offline {
            offline_facts(&mut rows, d, &lines);
        } else {
            adapter_facts(&mut rows, i, d, &lines, names);
            i += 1;
        }
    }
    rows
}
