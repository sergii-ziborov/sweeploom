//! Memory › Hardware: installed RAM, slots, type, form factor, speed and every module, read from the
//! firmware tables without admin rights.

use eframe::egui;
use sweeploom_hostperf::RamInfo;

use super::kit::{self, Fact, fact, group};
use super::memory::parts;
use crate::app::SweepLoomApp;
use crate::format::format_bytes;

fn opt(v: Option<String>) -> String {
    v.unwrap_or_else(|| "—".into())
}

fn mts(v: Option<u32>) -> String {
    v.map_or("—".into(), |s| format!("{s} MT/s"))
}

/// Every fact of the tab.
pub(super) fn rows(ram: &RamInfo, usable: u64) -> Vec<Fact> {
    let slots = match (ram.slots_used, ram.slots_total) {
        (Some(u), Some(t)) => format!("{u} of {t}"),
        (Some(u), None) => format!("{u} used"),
        _ => "—".into(),
    };
    let reserved = ram
        .installed
        .map(|i| i.saturating_sub(usable))
        .filter(|r| *r > 0);
    let mut rows = vec![
        group("Installed"),
        fact(
            "Installed",
            kit::bytes(ram.installed),
            "RAM on the board, as the firmware reports it.",
        ),
        fact(
            "Usable",
            format_bytes(usable),
            "What the OS can use after hardware reservations.",
        ),
        fact(
            "Reserved by hardware",
            kit::bytes(reserved),
            "Installed minus usable: firmware, integrated graphics and devices.",
        ),
        fact(
            "Slots used",
            slots,
            "Filled memory sockets. A free slot means you can add RAM without replacing any.",
        ),
        fact(
            "Type",
            opt(ram.kind.clone()),
            "Memory generation (DDR4, DDR5, LPDDR5…).",
        ),
        fact(
            "Form factor",
            opt(ram.form.clone()),
            "DIMM is desktop, SODIMM laptop; soldered memory cannot be upgraded.",
        ),
        fact(
            "Speed (rated)",
            mts(ram.speed_mts()),
            "The fastest the modules are rated for.",
        ),
        fact(
            "Speed (running)",
            mts(ram.configured_mts()),
            "What the board runs them at now; lower than rated means XMP/EXPO is off.",
        ),
        fact(
            "Error correction",
            ram.ecc.map_or("—", |e| if e { "ECC" } else { "None" }),
            "ECC memory detects and fixes bit flips (servers, workstations).",
        ),
    ];
    for (i, m) in ram.modules.iter().enumerate() {
        rows.push(group(&format!("Module {} · {}", i + 1, m.locator)));
        rows.push(fact(
            "Size",
            format_bytes(m.size),
            "Capacity of this module.",
        ));
        rows.push(fact(
            "Speed (rated / running)",
            format!("{} / {}", mts(m.speed_mts), mts(m.configured_mts)),
            "What the module is rated for, and what the board runs it at.",
        ));
        rows.push(fact(
            "Maker · part",
            format!("{} · {}", opt(m.manufacturer.clone()), opt(m.part.clone())),
            "Who made it and its part number, for buying a matching module.",
        ));
    }
    rows
}

pub(super) fn hardware(app: &mut SweepLoomApp, ui: &mut egui::Ui) {
    let Some(ram) = app.vitals.latest().map(|n| n.info.ram.clone()) else {
        kit::empty(ui, "Collecting the first reading…");
        return;
    };
    let usable = parts(app).total;
    if ram == RamInfo::default() {
        kit::empty(
            ui,
            "This system does not describe its memory modules to programs without admin rights.",
        );
        return;
    }
    kit::facts(ui, "vitals-memory-hw", &rows(&ram, usable));
}
