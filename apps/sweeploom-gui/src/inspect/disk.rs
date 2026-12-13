//! Disk tab: I/O tiles and graph, then the open files of every process in scope.
//! The two halves are independent: a process whose files cannot be listed may
//! still show live I/O.

use std::collections::HashSet;
use std::path::{Path, PathBuf};
use std::time::{Duration, Instant, SystemTime, UNIX_EPOCH};

use eframe::egui::{self, Align, Layout, RichText};
use sweeploom_core::ProcessKey;
use sweeploom_procio::{Listing, OpenKind};

use super::disk_job::MAX_MEMBERS;
use super::disk_rows;
use super::disk_state::{self, Files};
use super::disk_tree;
use super::facts;
use super::io_graph;
use super::io_series::Series;
use super::io_track::IoState;
use super::parts::{self, Tile};
use super::scope::{self, State};
use super::{Action, Open};
use crate::app::SweepLoomApp;
use crate::theme;
use crate::widgets;
use crate::widgets::fit::{self, Tier};

/// Everything the Disk tab draws. Data in, actions out.
pub(super) struct DiskView<'a> {
    pub io: IoState,
    pub series: Series,
    pub files: Files,
    pub exe: Option<&'a Path>,
    pub cwd: Option<&'a Path>,
    pub home: &'a Path,
    pub expanded: &'a HashSet<PathBuf>,
    pub filter: &'a str,
    pub age: Option<Duration>,
    pub capped: Option<(usize, usize)>,
    pub busy: bool,
    pub whole_session: bool,
}

/// Gather the Disk tab inputs for the current scope.
pub(super) fn build<'a>(app: &'a SweepLoomApp, open: &'a Open, state: State) -> DiskView<'a> {
    // Open files and I/O are only ever read now: the scope and the names come
    // from the live state, whatever moment the other tabs show (D11).
    let keys = scope::job_keys(open, app);
    let listed = scope::disk_keys(&keys, app);
    let live = crate::rewind::live(app).snapshot;
    let members: Vec<(ProcessKey, String)> = listed
        .iter()
        .map(|key| {
            let process = live.and_then(|s| s.processes.iter().find(|p| p.key == *key));
            let label = process.map_or_else(
                || format!("pid {}", key.pid),
                |process| format!("{} · {}", process.name, process.pid),
            );
            (*key, label)
        })
        .collect();
    let now = Instant::now();
    // The I/O graph reads the live rings, which is what the tab caption says.
    let now_ms = SystemTime::now()
        .duration_since(UNIX_EPOCH)
        .map_or(0, |since| u64::try_from(since.as_millis()).unwrap_or(0));
    let target = scope::shown_process(open, app);
    DiskView {
        io: app.inspect.io.state(),
        series: app.inspect.io.series(&app.history, now, now_ms),
        files: disk_state::collect(
            &app.inspect.disk,
            &members,
            keys.len() > 1,
            if app.rewind.is_rewound() {
                scope::running_now(open, app)
            } else {
                state == State::Running
            },
        ),
        exe: target.and_then(|process| process.exe.as_deref()),
        cwd: target.and_then(|process| process.cwd.as_deref()),
        home: &app.locations.home,
        expanded: &open.disk_ui.expanded,
        filter: &open.disk_ui.filter,
        age: app.inspect.disk.age(&listed, now),
        capped: (keys.len() > MAX_MEMBERS).then_some((MAX_MEMBERS, keys.len())),
        busy: app.inspect.disk.in_flight(),
        whole_session: scope::target(open).is_none(),
    }
}

/// Open files over keys that have been listed, for the tab badge.
pub(super) fn badge(app: &SweepLoomApp, keys: &[ProcessKey]) -> Option<usize> {
    let mut found = None;
    for key in keys {
        if let Some(Listing::Files { items, .. }) =
            app.inspect.disk.cache.get(key).map(|entry| &entry.listing)
        {
            let files = items
                .iter()
                .filter(|file| file.kind == OpenKind::File)
                .count();
            found = Some(found.unwrap_or(0) + files);
        }
    }
    found
}

/// What the OS counts, one sentence under the graph.
fn counting_note() -> &'static str {
    if cfg!(windows) {
        "Windows counts all I/O here (files, pipes, network). Rates are per process; no OS reports I/O per file."
    } else if cfg!(target_os = "macos") {
        "macOS counts bytes the disk moved for this process. Rates are per process; no OS reports I/O per file."
    } else {
        "Linux counts bytes the storage layer moved for this process. Rates are per process; no OS reports I/O per file."
    }
}

/// Tiles, graph, facts and the file list. The list takes the rest of the body;
/// at the smallest tier the two path rows are left to the Overview tab.
pub(super) fn draw(ui: &mut egui::Ui, v: &DiskView<'_>, tier: Tier, actions: &mut Vec<Action>) {
    ui.spacing_mut().item_spacing.y = 0.0;
    io_area(ui, v, tier);
    if !v.whole_session && tier != Tier::Tight {
        ui.spacing_mut().item_spacing.y = 8.0;
        parts::path_row(ui, "Working directory", v.cwd, actions);
        parts::path_row(ui, "Executable", v.exe, actions);
        ui.add_space(theme::SM);
        ui.spacing_mut().item_spacing.y = 0.0;
    }
    files_area(ui, v, actions);
}

fn io_area(ui: &mut egui::Ui, v: &DiskView<'_>, tier: Tier) {
    let tiles = match &v.io {
        IoState::Loading => word_tiles("…", ""),
        IoState::NotReadable(_) => word_tiles("Not readable", ""),
        IoState::Ready {
            read_total,
            write_total,
            rates,
            ..
        } => ready_tiles(*read_total, *write_total, *rates),
    };
    let height = match tier {
        Tier::Roomy => 78.0,
        Tier::Compact => 70.0,
        Tier::Tight => 60.0,
    };
    parts::tile_row(ui, &tiles, height, tier);
    ui.add_space(theme::SM);
    match &v.io {
        IoState::NotReadable(reason) => {
            widgets::caption(ui, reason.as_str());
        }
        IoState::Ready {
            unreadable, count, ..
        } => {
            let mut note = counting_note().to_owned();
            if *unreadable > 0 {
                note.push_str(&format!(
                    "\n{unreadable} of {count} processes are not readable."
                ));
            }
            io_graph::draw(ui, &v.series, tier, &note);
            if tier == Tier::Roomy {
                ui.add_space(theme::XS);
                widgets::caption(ui, counting_note());
                if *unreadable > 0 {
                    widgets::caption(
                        ui,
                        format!("{unreadable} of {count} processes are not readable."),
                    );
                }
            }
        }
        IoState::Loading => {}
    }
    ui.add_space(theme::SM);
}

fn word_tiles(value: &str, sub: &str) -> Vec<Tile> {
    ["Read total", "Written", "Read now", "Write now"]
        .into_iter()
        .map(|label| Tile::word(label, value, sub))
        .collect()
}

fn ready_tiles(read: u64, write: u64, rates: Option<(f64, f64)>) -> Vec<Tile> {
    let now = |label: &'static str, rate: Option<f64>| {
        rate.map_or_else(
            || Tile::word(label, "…", ""),
            |rate| Tile::new(label, facts::rate(rate), String::new()),
        )
    };
    vec![
        Tile::new("Read total", facts::size(read), String::new()),
        Tile::new("Written", facts::size(write), String::new()),
        now("Read now", rates.map(|(read, _)| read)),
        now("Write now", rates.map(|(_, write)| write)),
    ]
}

fn files_area(ui: &mut egui::Ui, v: &DiskView<'_>, actions: &mut Vec<Action>) {
    let Files::Ready(ready) = &v.files else {
        header(ui, v, None, actions);
        disk_state::draw_state(ui, &v.files);
        return;
    };
    let folders = disk_tree::group(&ready.items, v.home, v.filter);
    header(ui, v, Some(disk_tree::totals(&folders)), actions);
    disk_state::draw_caveats(ui, ready, v.capped);
    let all_open = !v.filter.trim().is_empty();
    let lines = disk_tree::flatten(&folders, v.expanded, all_open);
    if lines.is_empty() {
        widgets::caption(ui, "No open files match.");
        return;
    }
    // The caption under the list is 22 pt; the list takes the rest.
    fit::trailing(ui, 22.0, |ui, body| {
        let height = body + fit::TABLE_HEAD;
        disk_rows::list(ui, &lines, height, "inspect-files", actions);
    });
    ui.add_space(theme::XS);
    widgets::caption(
        ui,
        "Mapped modules (DLLs, dylibs) are not open files and are not listed.",
    );
}

fn header(
    ui: &mut egui::Ui,
    v: &DiskView<'_>,
    totals: Option<(usize, usize)>,
    actions: &mut Vec<Action>,
) {
    ui.horizontal(|ui| {
        ui.spacing_mut().item_spacing.x = theme::SM;
        ui.label(RichText::new("Open files").size(13.5).strong());
        if let Some((files, folders)) = totals {
            let noun = if files == 1 { "file" } else { "files" };
            let unit = if folders == 1 { "folder" } else { "folders" };
            widgets::caption(ui, format!("{files} {noun} in {folders} {unit}"));
        }
        ui.with_layout(Layout::right_to_left(Align::Center), |ui| {
            let updated = match (v.busy, v.age) {
                (true, _) => "reading…".to_owned(),
                (false, Some(age)) if age.as_secs() >= 2 => {
                    format!("updated {} ago", facts::age(age))
                }
                (false, Some(_)) => "updated just now".to_owned(),
                (false, None) => String::new(),
            };
            widgets::caption(ui, updated);
            if widgets::button(ui, "Refresh", !v.busy).clicked() {
                actions.push(Action::RefreshDisk);
            }
            let mut text = v.filter.to_owned();
            let field = ui.add(
                egui::TextEdit::singleline(&mut text)
                    .id(egui::Id::new("inspect-disk-filter"))
                    .hint_text(RichText::new("Filter path").color(theme::muted(ui)))
                    .desired_width(200.0)
                    .margin(egui::Margin::symmetric(8, 4)),
            );
            if field.changed() {
                actions.push(Action::DiskFilter(text));
            }
        });
    });
    ui.add_space(theme::XS);
}
