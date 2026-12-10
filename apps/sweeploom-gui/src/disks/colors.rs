//! Colors of the Disks pages, derived from the theme. Owner: D3.
//!
//! **Stub.** Simple theme mappings until D3 lands the full palette of section 3.2.

use eframe::egui::{Color32, Ui};
use sweeploom_disks::{BarPart, KeepWhy, PartKind, SpaceClass};

use crate::theme::{self, Tone};

/// Fill of a space class: Easy green, Review amber, Keep slate, blue or violet, Free inset.
pub(crate) fn class_fill(ui: &Ui, class: &SpaceClass) -> Color32 {
    match class {
        SpaceClass::Easy => theme::tone(ui, Tone::Ok),
        SpaceClass::Review => theme::tone(ui, Tone::Caution),
        SpaceClass::Keep(KeepWhy::System) | SpaceClass::Unmeasured => theme::series_rest(ui),
        SpaceClass::Keep(KeepWhy::Apps) => theme::tone(ui, Tone::Info),
        SpaceClass::Keep(KeepWhy::UserData) => theme::series(ui, 6),
        SpaceClass::Free => theme::inset(ui),
    }
}

/// Fill of a bar segment. Never green or amber, so a bar never reads as a cleanup verdict.
/// `ordinal` counts data volumes on the disk so far.
pub(crate) fn part_fill(ui: &Ui, part: &BarPart, ordinal: usize) -> Color32 {
    match part.kind {
        _ if part.boot => theme::accent(),
        PartKind::Basic => theme::series(ui, [0, 4, 2][ordinal.min(2)]),
        PartKind::Efi | PartKind::Msr | PartKind::Recovery => theme::series_rest(ui),
        PartKind::Foreign(_) => theme::band(ui, 3),
        _ => theme::inset(ui),
    }
}
