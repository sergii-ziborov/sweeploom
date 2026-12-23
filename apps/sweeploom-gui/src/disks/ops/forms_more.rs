//! The controls of every form, and the live-validated label field.

use eframe::egui::{self, RichText};
use sweeploom_disks::plan::{FAT32_MAX, UNITS, label_limit, label_problem};
use sweeploom_disks::safety_rules::size_text;
use sweeploom_disks::{FsChoice, FsKind, OptimizeMode};

use super::forms::{Form, MIB};
use crate::theme::{self, Tone};
use crate::widgets;

const GIB: f64 = (1u64 << 30) as f64;
/// Smallest new volume.
const MIN_NEW: u64 = 16 * MIB;

const fn fs_kind(fs: FsChoice) -> FsKind {
    match fs {
        FsChoice::Ntfs => FsKind::Ntfs,
        FsChoice::ExFat => FsKind::ExFat,
        FsChoice::Fat32 => FsKind::Fat32,
    }
}

fn caption(ui: &mut egui::Ui, text: &str) {
    ui.label(RichText::new(text).size(12.0).color(theme::muted(ui)));
}

/// A label field checked as the user types against the rules of `fs`.
pub(crate) fn label_field(ui: &mut egui::Ui, label: &mut String, fs: FsChoice) -> bool {
    label_edit(ui, label, label_limit(fs_kind(fs)))
}

fn label_edit(ui: &mut egui::Ui, label: &mut String, limit: usize) -> bool {
    ui.label(RichText::new("Label").color(theme::muted(ui)));
    let problem = label_problem(limit, label);
    let edit = egui::TextEdit::singleline(label)
        .desired_width(150.0)
        .char_limit(64)
        .hint_text("No label");
    let response = ui.add(edit);
    if let Some(problem) = problem {
        ui.label(
            RichText::new(problem)
                .size(12.0)
                .color(theme::tone(ui, Tone::Warn)),
        );
    }
    response.changed()
}

fn letter_combo(
    ui: &mut egui::Ui,
    salt: &str,
    letter: &mut Option<char>,
    letters: &[char],
) -> bool {
    let shown = letter.map_or_else(|| "None".to_owned(), |l| format!("{l}:"));
    let mut changed = false;
    ui.label(RichText::new("Drive letter").color(theme::muted(ui)));
    egui::ComboBox::from_id_salt(salt)
        .selected_text(shown)
        .width(80.0)
        .show_ui(ui, |ui| {
            changed |= ui.selectable_value(letter, None, "None").changed();
            let mut offered: Vec<char> = letters.to_vec();
            if let Some(current) = *letter
                && !offered.contains(&current)
            {
                offered.insert(0, current);
            }
            for l in offered {
                changed |= ui
                    .selectable_value(letter, Some(l), format!("{l}:"))
                    .changed();
            }
        });
    changed
}

/// A size slider in GB between `min` and `max` bytes, with a numeric field.
fn size_row(ui: &mut egui::Ui, size: &mut u64, min: u64, max: u64) -> bool {
    let mut gb = *size as f64 / GIB;
    let (lo, hi) = (min as f64 / GIB, max as f64 / GIB);
    let mut changed = false;
    ui.horizontal(|ui| {
        let width = (ui.available_width() - 150.0).max(120.0);
        ui.spacing_mut().slider_width = width;
        changed |= ui
            .add(egui::Slider::new(&mut gb, lo..=hi).show_value(false))
            .changed();
        changed |= ui
            .add(
                egui::DragValue::new(&mut gb)
                    .range(lo..=hi)
                    .speed(0.1)
                    .max_decimals(2)
                    .suffix(" GB"),
            )
            .changed();
    });
    if changed {
        *size = ((gb * GIB) as u64 / MIB * MIB).clamp(min, max);
    }
    changed
}

fn check(ui: &mut egui::Ui, fix: &mut bool, at_restart: bool) -> bool {
    let changed = widgets::segmented(ui, fix, &[(false, "Scan (read-only)"), (true, "Fix")]);
    let text = match (*fix, at_restart) {
        (false, _) => "Looks for file system errors while the volume stays in use.",
        (true, true) => "Fix at next restart: Windows checks the volume when it starts.",
        (true, false) => "The volume is unavailable for a few seconds while it is fixed.",
    };
    caption(ui, text);
    changed
}

fn optimize(ui: &mut egui::Ui, mode: &mut OptimizeMode, modes: &[OptimizeMode]) -> bool {
    let options: Vec<(OptimizeMode, &str)> = modes
        .iter()
        .map(|m| {
            let name = match m {
                OptimizeMode::Analyze => "Analyze",
                OptimizeMode::Defrag => "Defragment",
                OptimizeMode::Retrim => "TRIM",
            };
            (*m, name)
        })
        .collect();
    let changed = widgets::segmented(ui, mode, &options);
    if modes.contains(&OptimizeMode::Retrim) {
        caption(
            ui,
            "SSDs are never defragmented; TRIM tells the drive which blocks are free.",
        );
    } else {
        caption(
            ui,
            "Defragmenting a large hard drive can take hours. You can cancel it.",
        );
    }
    changed
}

fn format(ui: &mut egui::Ui, form: &mut Form) -> bool {
    let Form::Format {
        fs,
        label,
        quick,
        unit,
        fat32,
    } = form
    else {
        return false;
    };
    let mut changed = false;
    ui.horizontal(|ui| {
        let mut options = vec![(FsChoice::Ntfs, "NTFS"), (FsChoice::ExFat, "exFAT")];
        if *fat32 {
            options.push((FsChoice::Fat32, "FAT32"));
        }
        changed |= widgets::segmented(ui, fs, &options);
        ui.add_space(theme::MD);
        changed |= label_field(ui, label, *fs);
    });
    ui.horizontal(|ui| {
        let shown = unit.map_or_else(|| "Default".to_owned(), |u| format!("{} K", u / 1024));
        egui::ComboBox::from_id_salt("disks-op-unit")
            .selected_text(format!("Allocation unit: {shown}"))
            .show_ui(ui, |ui| {
                changed |= ui.selectable_value(unit, None, "Default").changed();
                for size in UNITS {
                    let text = format!("{} K", size / 1024);
                    changed |= ui.selectable_value(unit, Some(size), text).changed();
                }
            });
        ui.add_space(theme::MD);
        changed |= widgets::check_label(ui, quick, "Quick format").changed();
    });
    if !*quick {
        caption(
            ui,
            "Full format checks every sector: about 2 h per TB on an HDD.",
        );
    }
    changed
}

fn new_volume(ui: &mut egui::Ui, form: &mut Form) -> bool {
    let Form::NewVolume {
        gap,
        size,
        fs,
        label,
        letter,
        letters,
    } = form
    else {
        return false;
    };
    let mut changed = size_row(ui, size, MIN_NEW.min(gap.size), gap.size / MIB * MIB);
    ui.horizontal(|ui| {
        let mut options = vec![(FsChoice::Ntfs, "NTFS"), (FsChoice::ExFat, "exFAT")];
        if *size <= FAT32_MAX {
            options.push((FsChoice::Fat32, "FAT32"));
        }
        changed |= widgets::segmented(ui, fs, &options);
        ui.add_space(theme::MD);
        changed |= letter_combo(ui, "disks-op-new-letter", letter, letters);
    });
    ui.horizontal(|ui| changed |= label_field(ui, label, *fs));
    changed
}

fn resize(ui: &mut egui::Ui, form: &mut Form) -> bool {
    let Form::Resize {
        size,
        current,
        min,
        max,
        exact,
        note,
    } = form
    else {
        return false;
    };
    let changed = size_row(ui, size, *min, *max);
    let bounds = format!(
        "Now {} \u{b7} from {} to {}{}",
        size_text(*current),
        size_text(*min),
        size_text(*max),
        if *exact { "" } else { " (estimate)" }
    );
    caption(ui, &bounds);
    if let Some(note) = note {
        let color = theme::tone(ui, Tone::Caution);
        ui.add(egui::Label::new(RichText::new(note.as_str()).size(12.0).color(color)).wrap());
    } else if *min >= *current && *max <= *current {
        let color = theme::tone(ui, Tone::Caution);
        ui.label(
            RichText::new("Windows cannot change this size right now.")
                .size(12.0)
                .color(color),
        );
    }
    changed
}

fn clone(ui: &mut egui::Ui, form: &mut Form) -> bool {
    let Form::Clone {
        destination,
        destinations,
    } = form
    else {
        return false;
    };
    let shown = destination
        .as_ref()
        .and_then(|id| destinations.iter().find(|disk| &disk.id == id))
        .map_or_else(
            || "Choose a destination".to_owned(),
            |disk| {
                format!(
                    "Disk {} · {} · {}",
                    disk.id.number,
                    disk.model,
                    size_text(disk.size)
                )
            },
        );
    let mut changed = false;
    ui.label(RichText::new("Destination disk").color(theme::muted(ui)));
    egui::ComboBox::from_id_salt("disks-op-clone-destination")
        .selected_text(shown)
        .width(ui.available_width())
        .show_ui(ui, |ui| {
            for disk in destinations.iter() {
                let label = format!(
                    "Disk {} · {} · {}",
                    disk.id.number,
                    disk.model,
                    size_text(disk.size)
                );
                changed |= ui
                    .selectable_value(destination, Some(disk.id.clone()), label)
                    .changed();
            }
        });
    if destinations.is_empty() {
        caption(ui, "No eligible physical disk is available.");
    }
    caption(
        ui,
        "Every byte is copied. A live Windows source is crash-consistent, not a point-in-time snapshot.",
    );
    caption(
        ui,
        "The destination goes offline during copying. Cancelling can leave a partial clone offline.",
    );
    changed
}

/// Draw the controls of `form`. Returns true when a value changed.
pub(crate) fn draw(ui: &mut egui::Ui, form: &mut Form) -> bool {
    match form {
        Form::Check { fix, at_restart } => check(ui, fix, *at_restart),
        Form::Optimize { mode, modes } => optimize(ui, mode, modes),
        Form::Format { .. } => format(ui, form),
        Form::Delete => false,
        Form::Analyze => {
            caption(
                ui,
                "Reads, once, with admin rights: the used and free space map, exact",
            );
            caption(
                ui,
                "resize limits, SMART counters and BitLocker state. Nothing is changed.",
            );
            false
        }
        Form::NewVolume { .. } => new_volume(ui, form),
        Form::Resize { .. } => resize(ui, form),
        Form::Clone { .. } => clone(ui, form),
        Form::Letter { letter, letters } => {
            let changed = ui
                .horizontal(|ui| letter_combo(ui, "disks-op-letter", letter, letters))
                .inner;
            caption(
                ui,
                "Programs and shortcuts that use the old letter stop finding it.",
            );
            changed
        }
        Form::Label { label, limit } => {
            let limit = *limit;
            ui.horizontal(|ui| label_edit(ui, label, limit)).inner
        }
    }
}
