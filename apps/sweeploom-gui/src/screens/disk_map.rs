//! Disk map for a finished Explorer scan.
//!
//! Rings of folders around the scan root. Click a folder to open it, the middle to go up. Free
//! space is drawn only when the scan root is that volume and the scanned bytes fit in what the
//! volume reports.

use std::path::{Path, PathBuf};

use eframe::egui;
use sweeploom_storage::{DirectoryNode, path_is_under, same_path};

use super::disk_map_layout::{Opts, breadcrumbs, caption, find, is_mixed, layout, root_label};
use super::disk_map_paint::{self, Frame, Picked};
use crate::format::format_bytes;

/// Volume totals reported by the OS, in bytes. `available` is what the OS still calls free.
#[derive(Clone, Copy)]
pub struct Volume {
    pub total: u64,
    pub available: u64,
}

/// True while the Explorer shows the map instead of the list.
pub fn is_on(ui: &egui::Ui) -> bool {
    ui.data(|data| {
        data.get_temp::<bool>(egui::Id::new("sweeploom-disk-map"))
            .unwrap_or(false)
    })
}

/// Remember the List | Map switch.
pub fn set_on(ui: &egui::Ui, on: bool) {
    ui.data_mut(|data| data.insert_temp(egui::Id::new("sweeploom-disk-map"), on));
}

/// Volume whose mount is exactly `root`.
#[must_use]
pub fn volume_of(root: &Path, volumes: &[(PathBuf, u64, u64)]) -> Option<Volume> {
    let (_, total, available) = volumes.iter().find(|(mount, _, _)| mount == root)?;
    (*total > 0).then_some(Volume {
        total: *total,
        available: *available,
    })
}

/// Sets the scan root. The walk starts only when Scan is pressed.
pub fn pick(ui: &mut egui::Ui, volumes: &[(PathBuf, u64, u64)], scan_root: &str) -> Option<String> {
    let mut chosen = None;
    let current = Path::new(scan_root);
    ui.horizontal_wrapped(|ui| {
        for (mount, total, free) in listed(volumes) {
            let label = format!("{} · {} free", volume_name(mount), format_bytes(*free));
            let tip = format!(
                "{} · {} total. Sets the scan root. Press Scan to walk it.",
                crate::format::short_path(mount),
                format_bytes(*total)
            );
            if ui
                .selectable_label(current == mount.as_path(), label)
                .on_hover_text(tip)
                .clicked()
            {
                chosen = Some(mount.display().to_string());
            }
        }
    });
    chosen
}

/// Sunburst of `root`. `volume` adds Free when the scan is that whole volume.
/// `zoom` is shared with the All list, so changing views keeps the same folder.
pub fn show(
    ui: &mut egui::Ui,
    root: &DirectoryNode,
    volume: Option<Volume>,
    zoom: &mut Option<PathBuf>,
) {
    if zoom
        .as_deref()
        .is_some_and(|path| find(root, path).is_none())
    {
        *zoom = None;
    }
    let min_sweep = std::f32::consts::TAU / 360.0;
    let mixed = is_mixed(root, volume.map(|v| (v.total, v.available)));
    let trail = breadcrumbs(root, zoom.as_deref(), min_sweep, mixed);
    if let Some(index) = crumbs(ui, &trail) {
        *zoom = trail[index].1.clone();
    }
    let node = zoom
        .as_deref()
        .and_then(|path| find(root, path))
        .unwrap_or(root);
    let (rect, response) = ui.allocate_exact_size(
        egui::vec2(
            ui.available_width(),
            // The last block of the page takes what is left, minus the caption and the note right below it.
            (ui.available_height() - 52.0).max(200.0),
        ),
        egui::Sense::click(),
    );
    let radius = rect.width().min(rect.height()) * 0.48;
    let whole = node.path == root.path;
    let opts = Opts::for_radius(
        radius,
        volume.filter(|_| whole).map(|v| (v.total, v.available)),
    );
    let laid = layout(node, &opts);
    let frame = Frame {
        centre: rect.center(),
        radius,
        rings: opts.rings,
    };
    let hover = response
        .hover_pos()
        .and_then(|pos| disk_map_paint::pick(&laid, frame, pos));
    disk_map_paint::draw(ui, frame, &laid, hover);
    if response.clicked() {
        match hover {
            Some(Picked::Arc(index)) => {
                if let Some(path) = laid.arcs[index].path.clone() {
                    *zoom = Some(path);
                }
            }
            Some(Picked::Centre) if trail.len() > 1 => *zoom = trail[trail.len() - 2].1.clone(),
            _ => {}
        }
    }
    let base = volume
        .filter(|_| whole && laid.mixed)
        .map_or(laid.centre_bytes, |v| v.total);
    let base_label = root_label(&laid.centre);
    let caption = match hover {
        Some(Picked::Arc(index)) => caption(&laid.arcs[index], base, &base_label),
        _ => format!(
            "{} · {}",
            laid.centre_label,
            format_bytes(laid.centre_bytes)
        ),
    };
    ui.label(caption);
    volume_note(ui, volume.filter(|_| whole), laid.mixed);
}

/// Exact folder breadcrumbs for the All list. They and the map edit the same path.
pub fn location(ui: &mut egui::Ui, root: &DirectoryNode, current: &mut Option<PathBuf>) {
    if current
        .as_deref()
        .is_some_and(|path| find(root, path).is_none())
    {
        *current = None;
    }
    let mut trail = vec![root];
    if let Some(path) = current.as_deref() {
        while !same_path(&trail.last().expect("the root is present").path, path) {
            let node = trail.last().expect("the root is present");
            let Some(next) = node
                .children
                .iter()
                .find(|child| path_is_under(path, &child.path))
            else {
                break;
            };
            trail.push(next);
        }
    }
    let mut picked = None;
    ui.horizontal_wrapped(|ui| {
        for (index, node) in trail.iter().enumerate() {
            if index > 0 {
                ui.label(egui::RichText::new("›").color(crate::theme::muted(ui)));
            }
            let label = root_label(&node.path);
            if index + 1 == trail.len() {
                ui.label(egui::RichText::new(label).strong());
            } else if ui.link(label).clicked() {
                picked = Some(if index == 0 {
                    None
                } else {
                    Some(node.path.clone())
                });
            }
        }
    });
    ui.add_space(crate::theme::XS);
    if let Some(path) = picked {
        *current = path;
    }
}

/// Breadcrumb links. The index of the segment clicked, if any.
fn crumbs(ui: &mut egui::Ui, trail: &[(String, Option<PathBuf>)]) -> Option<usize> {
    let mut picked = None;
    ui.horizontal_wrapped(|ui| {
        for (index, (name, _)) in trail.iter().enumerate() {
            if index > 0 {
                ui.label(egui::RichText::new("›").color(crate::theme::muted(ui)));
            }
            if index + 1 == trail.len() {
                ui.label(egui::RichText::new(name).strong());
            } else if ui.link(name).clicked() {
                picked = Some(index);
            }
        }
    });
    picked
}

fn volume_note(ui: &mut egui::Ui, volume: Option<Volume>, mixed: bool) {
    let Some(volume) = volume else {
        return;
    };
    let mut line = format!(
        "The volume reports {} free of {}.",
        format_bytes(volume.available),
        format_bytes(volume.total)
    );
    if !mixed {
        line.push_str(" Free space is left out because it does not fit the scan.");
    }
    ui.label(
        egui::RichText::new(line)
            .size(12.0)
            .color(crate::theme::muted(ui)),
    );
}

fn listed(volumes: &[(PathBuf, u64, u64)]) -> Vec<&(PathBuf, u64, u64)> {
    let mut rows: Vec<_> = volumes
        .iter()
        .filter(|(mount, total, _)| *total > 0 && !system_volume(mount))
        .collect();
    rows.sort_by_key(|(mount, _, _)| volume_rank(mount));
    rows
}

/// macOS lists the sealed system volumes next to the data volume; only the data one is a choice.
#[cfg(target_os = "macos")]
fn system_volume(mount: &Path) -> bool {
    mount.starts_with("/System/Volumes") && mount != Path::new("/System/Volumes/Data")
}

#[cfg(not(target_os = "macos"))]
fn system_volume(_mount: &Path) -> bool {
    false
}

#[cfg(target_os = "macos")]
fn volume_rank(mount: &Path) -> u8 {
    if mount == Path::new("/System/Volumes/Data") {
        0
    } else if mount == Path::new("/") {
        1
    } else {
        2
    }
}

#[cfg(not(target_os = "macos"))]
fn volume_rank(_mount: &Path) -> u8 {
    0
}

fn volume_name(mount: &Path) -> String {
    if mount == Path::new("/System/Volumes/Data") {
        "This Mac".to_owned()
    } else if mount == Path::new("/") {
        "System".to_owned()
    } else if let Some(drive) = drive_name(mount) {
        drive
    } else {
        mount
            .file_name()
            .and_then(|name| name.to_str())
            .unwrap_or("Volume")
            .to_owned()
    }
}

/// `C:` for `C:\`.
fn drive_name(mount: &Path) -> Option<String> {
    let text = crate::format::short_path(mount);
    let trimmed = text.trim_end_matches(['/', '\\']);
    (trimmed.len() == 2 && trimmed.ends_with(':')).then(|| trimmed.to_owned())
}
