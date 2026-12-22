//! View state of the Disks pages: zoom path, overlays, hover and the caches that keep the
//! per-frame work small. Owner: D3.
//!
//! The helpers at the bottom resolve the volume a page works on from the current snapshot;
//! selections hold ids and extents, so every frame looks them up again.

use std::path::{Path, PathBuf};

use eframe::egui::{
    self, Align, CornerRadius, Layout, Rect, Sense, StrokeKind, UiBuilder, Vec2, vec2,
};
use sweeploom_disks::{Bus, Disk, DiskSnapshot, Media, Partition, Volume, VolumeId};

use crate::app::SweepLoomApp;

#[path = "view_acts.rs"]
pub(super) mod acts;
#[cfg(test)]
#[path = "fit_tests.rs"]
mod fit_tests;
#[path = "hints.rs"]
pub(super) mod hints;
#[cfg(debug_assertions)]
#[path = "view_shot.rs"]
mod shot;
#[cfg(test)]
#[path = "views_tests.rs"]
mod views_tests;
#[cfg(test)]
#[path = "views_tests_more.rs"]
mod views_tests_more;

pub(super) use super::layout_view::Overlays;
pub(super) use super::space::TreeCache;

/// Zoom path, overlays and hover, kept between frames.
#[derive(Default)]
pub(crate) struct ViewState {
    /// Bytes classed Easy on the picked volume, once it has been scanned. Feeds the Space map badge.
    pub(super) easy_bytes: Option<u64>,
    /// The folder the treemap is zoomed into; `None` is the volume root.
    pub(crate) zoom: Option<PathBuf>,
    /// Cleanup hints and the stamp they were built for.
    pub(super) hints: Option<hints::HintsCache>,
    /// The classified scan of the picked volume.
    pub(super) tree: Option<TreeCache>,
    /// Layout overlays on or off.
    pub(super) overlays: Overlays,
    /// The volume a map job was started for.
    pub(super) mapped: Option<VolumeId>,
    /// The selected cell of the Layout map.
    pub(super) cell: Option<usize>,
    /// Draw as the Mac App Store edition does (tests only).
    pub(super) force_store: bool,
    /// Home folder of the fake machine, set when a fake scan is shown (shots and tests), so the
    /// path rules see C:\Users\me rather than this computer's profile.
    pub(crate) fake_home: Option<PathBuf>,
    /// A file whose cells pulse on the Layout map, as if its row were hovered (shots).
    pub(super) pulse: Option<usize>,
    /// Dialog states a shot asked for, applied on the next Drives frame.
    #[cfg(debug_assertions)]
    pub(super) shot: Vec<shot::ShotOp>,
}

impl ViewState {
    /// Bytes classed Easy on the picked volume, once it has been scanned. Feeds the Space map badge.
    pub(crate) fn easy_bytes(&self) -> Option<u64> {
        self.easy_bytes
    }

    /// Invalidate every classified-map structure that can contain a removed path.
    pub(crate) fn after_delete(&mut self, removed: &[PathBuf]) {
        if self
            .zoom
            .as_ref()
            .is_some_and(|zoom| removed.iter().any(|path| zoom.starts_with(path)))
        {
            self.zoom = None;
        }
        self.tree = None;
        self.hints = None;
    }
}

/// A volume with the partition and disk it sits on.
pub(super) struct VolRef<'a> {
    pub disk: &'a Disk,
    pub part: &'a Partition,
    pub volume: &'a Volume,
}

/// Volumes a page can map: those with a drive letter or a mount point and a known size.
pub(super) fn volumes(snapshot: &DiskSnapshot) -> Vec<VolRef<'_>> {
    let mut out = Vec::new();
    for disk in &snapshot.disks {
        for part in &disk.partitions {
            let Some(volume) = part.volume.as_ref() else {
                continue;
            };
            let named = !volume.letters.is_empty() || !volume.mount_points.is_empty();
            if named && volume.total > 0 {
                out.push(VolRef { disk, part, volume });
            }
        }
    }
    out
}

/// The picked volume, else the Windows volume, else the first one.
pub(super) fn pick<'a>(
    snapshot: &'a DiskSnapshot,
    picked: Option<&VolumeId>,
) -> Option<VolRef<'a>> {
    let mut all = volumes(snapshot);
    let boot = snapshot.host.boot_volume.as_ref();
    let at = [picked, boot]
        .into_iter()
        .flatten()
        .find_map(|id| all.iter().position(|item| &item.volume.id == id))
        .unwrap_or(0);
    (at < all.len()).then(|| all.swap_remove(at))
}

/// The folder a scan of `volume` starts from: `C:\` or its first mount point.
pub(super) fn root_of(volume: &Volume) -> Option<PathBuf> {
    match volume.letters.first() {
        Some(letter) => Some(PathBuf::from(format!("{letter}:\\"))),
        None => volume.mount_points.first().cloned(),
    }
}

/// Short name of a volume: `C:`, else the label, else the mount point.
pub(super) fn short_name(volume: &Volume) -> String {
    if let Some(letter) = volume.letters.first() {
        return format!("{letter}:");
    }
    if !volume.label.is_empty() {
        return volume.label.clone();
    }
    volume
        .mount_points
        .first()
        .map_or_else(|| "Volume".to_owned(), |path| path.display().to_string())
}

/// True when pages draw as the Mac App Store edition does.
pub(super) fn store(app: &SweepLoomApp) -> bool {
    crate::edition::STORE || app.disks.ui.force_store
}

/// Both paths name the same folder, ignoring case and a trailing separator.
pub(super) fn same_root(a: &Path, b: &Path) -> bool {
    let fold = |path: &Path| {
        path.to_string_lossy()
            .replace('\\', "/")
            .trim_end_matches('/')
            .to_lowercase()
    };
    fold(a) == fold(b)
}

/// A card of a fixed size with 14 x 12 pt padding. Content is clipped to the card.
pub(super) fn fixed_card(ui: &mut egui::Ui, size: Vec2, add: impl FnOnce(&mut egui::Ui)) -> Rect {
    let (rect, _) = ui.allocate_exact_size(size, Sense::hover());
    ui.painter().rect(
        rect,
        CornerRadius::same(crate::theme::RADIUS_LG),
        crate::theme::card_fill(ui),
        crate::theme::card_stroke(ui),
        StrokeKind::Inside,
    );
    let inner = rect.shrink2(vec2(14.0, 12.0));
    let mut child = ui.new_child(
        UiBuilder::new()
            .max_rect(inner)
            .layout(Layout::top_down(Align::Min)),
    );
    child.set_clip_rect(rect.intersect(ui.clip_rect()));
    add(&mut child);
    rect
}

/// `1,204`: digits in groups of three.
pub(super) fn thousands(value: u64) -> String {
    let digits = value.to_string();
    let mut out = String::with_capacity(digits.len() + digits.len() / 3);
    for (index, digit) in digits.chars().enumerate() {
        if index > 0 && (digits.len() - index).is_multiple_of(3) {
            out.push(',');
        }
        out.push(digit);
    }
    out
}

const MONTHS: [&str; 12] = [
    "Jan", "Feb", "Mar", "Apr", "May", "Jun", "Jul", "Aug", "Sep", "Oct", "Nov", "Dec",
];

/// `(year, month 1 to 12, day)` of a unix millisecond stamp, in UTC.
fn civil(ms: u64) -> (i64, usize, i64) {
    let z = (ms / 86_400_000) as i64 + 719_468;
    let era = z.div_euclid(146_097);
    let doe = z.rem_euclid(146_097);
    let yoe = (doe - doe / 1_460 + doe / 36_524 - doe / 146_096) / 365;
    let doy = doe - (365 * yoe + yoe / 4 - yoe / 100);
    let mp = (5 * doy + 2) / 153;
    let day = doy - (153 * mp + 2) / 5 + 1;
    let month = if mp < 10 { mp + 3 } else { mp - 9 };
    (yoe + era * 400 + i64::from(month <= 2), month as usize, day)
}

/// `6 Dec`.
pub(super) fn short_date(ms: u64) -> String {
    let (_, month, day) = civil(ms);
    format!("{day} {}", MONTHS[month - 1])
}

/// `6 Dec 2026`.
pub(super) fn long_date(ms: u64) -> String {
    let (year, month, day) = civil(ms);
    format!("{day} {} {year}", MONTHS[month - 1])
}
/// How a disk is attached and what it is made of: `NVMe SSD`, `SATA HDD`, `USB`.
pub(super) fn bus_label(disk: &Disk) -> String {
    let bus = match &disk.bus {
        Bus::Nvme => "NVMe",
        Bus::Sata => "SATA",
        Bus::Sas => "SAS",
        Bus::Scsi => "SCSI",
        Bus::Usb => "USB",
        Bus::Sd => "SD",
        Bus::Virtual => "Virtual",
        Bus::Raid => "RAID",
        Bus::Other(name) => name,
    };
    let media = match disk.media {
        Media::Ssd => "SSD",
        Media::Hdd => "HDD",
        Media::Unknown => "",
    };
    format!("{bus} {media}").trim().to_owned()
}
