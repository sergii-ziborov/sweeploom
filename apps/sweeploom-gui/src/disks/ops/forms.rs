//! The per-operation forms: their values, defaults and the operation they describe. The
//! controls that edit them are in `forms_more`.

use sweeploom_disks::plan::{FAT32_MAX, free_letters};
use sweeploom_disks::safety::{self, repair_at_restart};
use sweeploom_disks::{
    Allow, Analysis, Disk, DiskId, DiskSnapshot, Extent, FsChoice, FsKind, Media, OpClass, OpKind,
    OptimizeMode, RepairMode, Spot, Target,
};

use crate::disks::Selection;

pub(crate) use super::forms_more::draw;
pub(crate) const MIB: u64 = 1 << 20;

/// The values a form holds.
#[derive(Clone, Debug, PartialEq)]
pub(crate) enum Form {
    /// Check & repair: scan, or fix (spot fix or at restart).
    Check { fix: bool, at_restart: bool },
    /// Optimize in one of the offered modes.
    Optimize {
        mode: OptimizeMode,
        modes: Vec<OptimizeMode>,
    },
    /// Format.
    Format {
        fs: FsChoice,
        label: String,
        quick: bool,
        unit: Option<u32>,
        fat32: bool,
    },
    /// Delete: no fields.
    Delete,
    /// New volume in a gap.
    NewVolume {
        gap: Extent,
        size: u64,
        fs: FsChoice,
        label: String,
        letter: Option<char>,
        letters: Vec<char>,
    },
    /// Resize between bounds.
    Resize {
        size: u64,
        current: u64,
        min: u64,
        max: u64,
        exact: bool,
        /// Why it cannot grow (or shrink), shown under the slider.
        note: Option<String>,
    },
    /// Drive letter.
    Letter {
        letter: Option<char>,
        letters: Vec<char>,
    },
    /// Volume label.
    Label { label: String, limit: usize },
    /// Analyze as admin: no fields.
    Analyze,
    /// Whole-disk clone destination.
    Clone {
        destination: Option<DiskId>,
        destinations: Vec<Disk>,
    },
}

/// The dialog title for a class.
pub(crate) const fn title(class: OpClass) -> &'static str {
    match class {
        OpClass::Check | OpClass::Repair => "Check & repair",
        OpClass::Optimize => "Optimize",
        OpClass::Format => "Format",
        OpClass::Delete => "Delete partition",
        OpClass::NewVolume => "New volume",
        OpClass::Shrink | OpClass::Extend => "Resize",
        OpClass::Letter | OpClass::Label => "Letter & label",
        OpClass::Analyze => "Analyze as admin",
        OpClass::Clone => "Clone disk",
    }
}

/// The disk and partition a selection names in `snap`.
pub(crate) fn spot<'a>(snap: &'a DiskSnapshot, selection: &Selection) -> Option<Spot<'a>> {
    let disk = sweeploom_disks::plan::find_disk(&snap.disks, selection.disk())?;
    Some(match selection {
        Selection::Disk(_) => Spot::Disk(disk),
        Selection::Partition { extent, .. } => {
            Spot::Partition(disk, disk.partitions.iter().find(|p| p.extent == *extent)?)
        }
        Selection::Free { extent, .. } => Spot::Free(disk, *extent),
    })
}

/// The target of a selection, with the volume id it has in `snap`.
pub(crate) fn target(snap: &DiskSnapshot, selection: &Selection) -> Target {
    let (extent, volume) = match spot(snap, selection) {
        Some(Spot::Partition(_, part)) => (part.extent, part.volume.as_ref().map(|v| v.id.clone())),
        Some(Spot::Free(_, extent)) => (extent, None),
        _ => (Extent::new(0, 0), None),
    };
    Target {
        disk: selection.disk().clone(),
        extent,
        volume,
    }
}

fn optimize_modes(disk: &Disk) -> Vec<OptimizeMode> {
    let hdd = disk.seek_penalty == Some(true) || disk.media == Media::Hdd;
    if hdd && !disk.removable {
        vec![OptimizeMode::Analyze, OptimizeMode::Defrag]
    } else if safety::trims(disk) {
        vec![OptimizeMode::Retrim]
    } else {
        vec![OptimizeMode::Analyze]
    }
}

impl Form {
    /// Defaults for `class` on `selection`.
    pub(crate) fn new(
        class: OpClass,
        snap: &DiskSnapshot,
        selection: &Selection,
        analysis: Option<&Analysis>,
    ) -> Self {
        let Some(spot) = spot(snap, selection) else {
            return Self::Delete;
        };
        let host = &snap.host;
        match (class, spot) {
            (OpClass::Check | OpClass::Repair, spot) => Self::Check {
                fix: class == OpClass::Repair,
                at_restart: repair_at_restart(&spot, host),
            },
            (OpClass::Optimize, Spot::Partition(disk, _)) => {
                let modes = optimize_modes(disk);
                Self::Optimize {
                    mode: modes[0],
                    modes,
                }
            }
            (OpClass::Format, Spot::Partition(disk, part)) => Self::Format {
                fs: if disk.removable {
                    FsChoice::ExFat
                } else {
                    FsChoice::Ntfs
                },
                label: part
                    .volume
                    .as_ref()
                    .map(|v| v.label.clone())
                    .unwrap_or_default(),
                quick: true,
                unit: None,
                fat32: part.extent.size <= FAT32_MAX,
            },
            (OpClass::NewVolume, Spot::Free(disk, gap)) => {
                let letters = free_letters(snap);
                Self::NewVolume {
                    gap,
                    size: gap.size / MIB * MIB,
                    fs: if disk.removable {
                        FsChoice::ExFat
                    } else {
                        FsChoice::Ntfs
                    },
                    label: "New Volume".to_owned(),
                    letter: letters.first().copied(),
                    letters,
                }
            }
            (OpClass::Shrink | OpClass::Extend, spot @ Spot::Partition(_, part)) => {
                let current = part.extent.size;
                let allow = |op| safety::allowed(op, &spot, host, analysis);
                let bound = |allow: &Allow| match allow {
                    Allow::Bounded { min, max, exact } => Some((*min, *max, *exact)),
                    _ => None,
                };
                let (shrink_allow, extend_allow) = (allow(OpClass::Shrink), allow(OpClass::Extend));
                let shrink = bound(&shrink_allow);
                let extend = bound(&extend_allow);
                let note = match (&extend_allow, &shrink_allow) {
                    (Allow::No(block), _) | (_, Allow::No(block)) => Some(block.text.clone()),
                    _ => None,
                };
                Self::Resize {
                    size: current,
                    current,
                    min: shrink.map_or(current, |b| b.0.min(current)),
                    max: extend.map_or(current, |b| b.1.max(current)),
                    exact: shrink.or(extend).is_some_and(|b| b.2),
                    note,
                }
            }
            (OpClass::Letter, Spot::Partition(_, part)) => Self::Letter {
                letter: part
                    .volume
                    .as_ref()
                    .and_then(|v| v.letters.first().copied()),
                letters: free_letters(snap),
            },
            (OpClass::Label, Spot::Partition(_, part)) => {
                let volume = part.volume.as_ref();
                Self::Label {
                    label: volume.map(|v| v.label.clone()).unwrap_or_default(),
                    limit: sweeploom_disks::plan::label_limit(
                        volume.map_or(FsKind::Ntfs, |v| v.fs),
                    ),
                }
            }
            (OpClass::Analyze, _) => Self::Analyze,
            (OpClass::Clone, Spot::Disk(disk)) => {
                let destinations = sweeploom_disks::clone::destinations(snap, disk);
                let destination = destinations.first().map(|disk| disk.id.clone());
                Self::Clone {
                    destination,
                    destinations,
                }
            }
            _ => Self::Delete,
        }
    }

    /// The operation the form describes now.
    pub(crate) fn op(&self) -> OpKind {
        match self {
            Self::Check { fix: false, .. } => OpKind::Check,
            Self::Check { at_restart, .. } => OpKind::Repair {
                mode: if *at_restart {
                    RepairMode::AtRestart
                } else {
                    RepairMode::SpotFix
                },
            },
            Self::Optimize { mode, .. } => OpKind::Optimize { mode: *mode },
            Self::Format {
                fs,
                label,
                quick,
                unit,
                ..
            } => OpKind::Format {
                fs: *fs,
                label: label.clone(),
                quick: *quick,
                unit: *unit,
            },
            Self::Delete => OpKind::Delete,
            Self::NewVolume {
                gap,
                size,
                fs,
                label,
                letter,
                ..
            } => OpKind::NewVolume {
                extent: Extent::new(gap.offset, (*size).min(gap.size)),
                fs: *fs,
                label: label.clone(),
                letter: *letter,
            },
            Self::Resize { size, .. } => OpKind::Resize { new_size: *size },
            Self::Letter { letter, .. } => OpKind::SetLetter { letter: *letter },
            Self::Label { label, .. } => OpKind::SetLabel {
                label: label.clone(),
            },
            Self::Analyze => OpKind::Analyze,
            Self::Clone { destination, .. } => OpKind::Clone {
                destination: destination.clone(),
            },
        }
    }

    /// Rows of 30 pt the controls take, for the dialog's height budget.
    pub(crate) const fn rows(&self) -> usize {
        match self {
            Self::Delete => 0,
            Self::Check { .. }
            | Self::Optimize { .. }
            | Self::Letter { .. }
            | Self::Label { .. } => 2,
            Self::Analyze | Self::Resize { .. } | Self::Clone { .. } => 3,
            Self::Format { .. } | Self::NewVolume { .. } => 3,
        }
    }
}
