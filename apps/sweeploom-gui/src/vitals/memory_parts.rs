//! Memory › Composition: every part of RAM (standby by priority, free and zeroed, compressed,
//! reserved), commit, kernel pools, page files, paging rates and the pressure rule that fired.

use eframe::egui;
use sweeploom_hostperf::MemParts;

use super::kit::{self, Fact, GAP, fact, group};
use super::memory::{page_word, parts, segments, tone};
use crate::app::SweepLoomApp;
use crate::format::format_bytes;
use crate::theme::Tone;
use crate::widgets;

fn share(part: Option<u64>, total: u64) -> String {
    part.map_or_else(
        || "—".to_owned(),
        |b| {
            format!(
                "{} · {:.1} %",
                format_bytes(b),
                b as f64 * 100.0 / total.max(1) as f64
            )
        },
    )
}

fn pressure_facts(rows: &mut Vec<Fact>, mem: &MemParts) {
    rows.extend([
        group("Pressure"),
        Fact {
            tone: tone(mem.pressure),
            ..fact("Verdict", mem.pressure.label(), "High: under 10 % available or commit near its limit. Elevated: under 20 % available or the disk is paging in hard.")
        },
        fact("Why", mem.pressure_why.clone(), "The rule that decided the verdict."),
        fact("Available", share(Some(mem.available), mem.total), "What programs can get right now without pushing anything to disk: free plus standby."),
    ]);
}

fn physical_facts(rows: &mut Vec<Fact>, mem: &MemParts, compressed: Option<u64>) {
    let t = mem.total;
    rows.extend([
        group("Physical memory"),
        fact("Usable by the OS", format_bytes(t), "Installed RAM minus what firmware and devices reserve."),
        fact("In use", share(mem.in_use.or(Some(mem.used())), t), "Pages programs and the OS hold now."),
        fact("Modified", share(mem.modified, t), "Changed pages waiting to be written to disk before they can be reused."),
        fact("Standby (total)", share(mem.standby, t), "Cached file and program pages. Instantly given to anyone who needs memory: this is not waste."),
        fact("· core priority", share(mem.standby_core, t), "Standby pages the OS protects longest (its own code and data)."),
        fact("· normal priority", share(mem.standby_normal, t), "Standby pages of programs and files you used recently."),
        fact("· reserve", share(mem.standby_reserve, t), "Low-priority cache, first to be reused."),
        fact("Free and zeroed", share(mem.free, t), "Pages nobody uses. Windows keeps this small on purpose and fills spare RAM with cache."),
        fact("· zeroed", share(mem.zeroed, t), "Free pages already wiped, ready to hand out at once."),
        fact("Compressed", share(compressed, t), "Pages squeezed in RAM instead of written to disk (memory compression)."),
        fact("Hardware reserved", kit::bytes(mem.hardware_reserved), "RAM the firmware or integrated graphics took before the OS started."),
        fact("File cache", kit::bytes(mem.cached), "File data the OS keeps mapped in RAM (system cache)."),
        fact("Wired", kit::bytes(mem.wired), "Memory the kernel pinned; it can never be paged out."),
        fact("App memory", kit::bytes(mem.app), "Memory apps allocated (macOS Activity Monitor's figure)."),
    ]);
}

fn commit_facts(rows: &mut Vec<Fact>, mem: &MemParts) {
    let ratio = match (mem.commit_used, mem.commit_limit) {
        (Some(u), Some(l)) if l > 0 => Some(u as f64 * 100.0 / l as f64),
        _ => None,
    };
    rows.extend([
        group("Commit"),
        fact(
            "Committed",
            kit::bytes(mem.commit_used),
            "Memory promised to programs. It can exceed RAM because the page file backs it.",
        ),
        fact(
            "Limit",
            kit::bytes(mem.commit_limit),
            "RAM plus page files. Programs fail to allocate past it.",
        ),
        fact(
            "Peak since boot",
            kit::bytes(mem.commit_peak),
            "The most ever committed since the last restart.",
        ),
        Fact {
            tone: if ratio.is_some_and(|r| r >= 90.0) {
                Tone::Warn
            } else {
                Tone::Neutral
            },
            ..fact(
                "Of limit",
                ratio.map_or("—".into(), |r| format!("{r:.0} %")),
                "Above 90 % Windows grows the page file or refuses allocations.",
            )
        },
        group("Kernel pools"),
        fact(
            "Paged pool",
            kit::bytes(mem.paged_pool),
            "Kernel and driver memory that may go to disk. Steady growth hints at a driver leak.",
        ),
        fact(
            "Non-paged pool",
            kit::bytes(mem.nonpaged_pool),
            "Kernel and driver memory that must stay in RAM. Above 1 GB is unusual.",
        ),
    ]);
}

fn paging_facts(rows: &mut Vec<Fact>, mem: &MemParts) {
    let rate = |v: Option<f32>| kit::per_s(v.map(f64::from));
    let hard = if mem.faults_ps.is_some_and(|f| f > 500.0) {
        Tone::Caution
    } else {
        Tone::Neutral
    };
    rows.extend([
        group("Paging"),
        fact("Page faults", rate(mem.page_faults_ps), "Times a program touched a page not in its working set. Most are served from RAM (soft)."),
        Fact {
            tone: hard,
            ..fact("Hard faults", rate(mem.faults_ps), "Pages read from disk. Sustained hundreds per second make the machine feel slow.")
        },
        fact("Pages written out", rate(mem.pages_out_ps), "Pages pushed to the page file to make room."),
        fact(format!("{} in use", page_word()), kit::bytes(mem.swap_used), "Memory moved to disk now."),
        fact(format!("{} size", page_word()), kit::bytes(mem.swap_total), "Total size of every page file or swap area."),
    ]);
    for file in &mem.page_files {
        rows.push(fact(
            format!("· {}", file.path),
            format!(
                "{} of {} · peak {}",
                format_bytes(file.used),
                format_bytes(file.size),
                format_bytes(file.peak)
            ),
            "One page file: in use now, its current size, and the most it held since boot.",
        ));
    }
}

/// Every fact of the tab; values the platform does not give are left out.
pub(super) fn rows(mem: &MemParts, compressed: Option<u64>) -> Vec<Fact> {
    let mut rows = Vec::new();
    pressure_facts(&mut rows, mem);
    physical_facts(&mut rows, mem, compressed);
    commit_facts(&mut rows, mem);
    paging_facts(&mut rows, mem);
    rows.retain(|r| (r.value != "—" && !r.value.is_empty()) || r.help.is_empty());
    rows
}

pub(super) fn composition(app: &mut SweepLoomApp, ui: &mut egui::Ui) {
    let mem = parts(app);
    let segs = segments(ui, &mem, true);
    widgets::segment_bar(ui, &segs, 14.0);
    ui.add_space(4.0);
    widgets::legend_line(ui, &segs);
    ui.add_space(GAP);
    let compressed = mem.compressed.or(app.vitals.compressed);
    kit::facts(ui, "vitals-memory-parts", &rows(&mem, compressed));
}
