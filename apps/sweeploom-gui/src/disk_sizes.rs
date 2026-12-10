//! Item sizes for the confirmation: measured off the UI thread, summed into a total.

use std::path::{Path, PathBuf};

use crossbeam_channel::Receiver;

use crate::format::{format_bytes, format_bytes_bound};

/// Size of one listed item.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(super) enum Size {
    Measuring,
    Known(u64),
    /// The walk failed; the total becomes a lower bound.
    Unknown,
}

/// Item sizes, measured off the UI thread for paths nothing has measured yet.
pub(super) struct Sizes {
    pub(super) slots: Vec<Size>,
    rx: Option<Receiver<(usize, Size)>>,
}

impl Sizes {
    /// Fixed sizes, for the shot tour and tests.
    #[cfg(any(debug_assertions, test))]
    pub(super) fn known(values: impl IntoIterator<Item = u64>) -> Self {
        Self {
            slots: values.into_iter().map(Size::Known).collect(),
            rx: None,
        }
    }

    pub(super) fn measure(paths: Vec<PathBuf>) -> Self {
        let (tx, rx) = crossbeam_channel::unbounded();
        let slots = vec![Size::Measuring; paths.len()];
        std::thread::spawn(move || {
            for (index, path) in paths.iter().enumerate() {
                if tx.send((index, measure_one(path))).is_err() {
                    break;
                }
            }
        });
        Self {
            slots,
            rx: Some(rx),
        }
    }

    /// Take what the worker has finished. True while some item is still being measured.
    pub(super) fn poll(&mut self) -> bool {
        if let Some(rx) = &self.rx {
            while let Ok((index, size)) = rx.try_recv() {
                if let Some(slot) = self.slots.get_mut(index) {
                    *slot = size;
                }
            }
        }
        let busy = self.slots.contains(&Size::Measuring);
        if !busy {
            self.rx = None;
        }
        busy
    }
}

fn measure_one(path: &Path) -> Size {
    let Ok(meta) = std::fs::symlink_metadata(path) else {
        return Size::Unknown;
    };
    if !meta.is_dir() {
        return Size::Known(meta.len());
    }
    match sweeploom_storage::directory_disk_usage(path) {
        Ok(usage) if usage.complete => Size::Known(usage.bytes),
        _ => Size::Unknown,
    }
}

/// Sum of the sizes known so far and whether every item contributed.
pub(super) fn total(slots: &[Size]) -> (u64, bool) {
    let sum = slots.iter().fold(0_u64, |sum, slot| match slot {
        Size::Known(bytes) => sum.saturating_add(*bytes),
        _ => sum,
    });
    (sum, slots.iter().all(|slot| matches!(slot, Size::Known(_))))
}

pub(super) fn size_text(slot: Size) -> String {
    match slot {
        Size::Known(bytes) => format_bytes(bytes),
        Size::Measuring => "Measuring…".to_owned(),
        Size::Unknown => "unknown".to_owned(),
    }
}

pub(super) fn total_text(slots: &[Size]) -> String {
    let (sum, complete) = total(slots);
    if sum == 0 && !complete && slots.contains(&Size::Measuring) {
        "Measuring…".to_owned()
    } else {
        format_bytes_bound(sum, complete)
    }
}

pub(super) fn summary(slots: &[Size]) -> String {
    let count = slots.len();
    let noun = if count == 1 { "item" } else { "items" };
    format!("{count} {noun} · {}", total_text(slots))
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn totals_are_lower_bounds_until_every_item_is_measured() {
        let slots = [Size::Known(1_500_000_000), Size::Known(500_000_000)];
        assert_eq!(total(&slots), (2_000_000_000, true));
        assert_eq!(total_text(&slots), "2.0 GB");
        let partial = [Size::Known(1_000_000), Size::Measuring];
        assert_eq!(total(&partial), (1_000_000, false));
        assert_eq!(total_text(&partial), "≥ 1.0 MB");
        assert_eq!(total_text(&[Size::Measuring]), "Measuring…");
        assert_eq!(
            total_text(&[Size::Known(2_000_000), Size::Unknown]),
            "≥ 2.0 MB"
        );
        assert_eq!(summary(&slots), "2 items · 2.0 GB");
        assert_eq!(summary(&slots[..1]), "1 item · 1.5 GB");
    }

    #[test]
    fn sizes_come_from_the_files_themselves() {
        let dir = std::env::temp_dir().join(format!("sweeploom-dialog-{}", std::process::id()));
        std::fs::create_dir_all(dir.join("inner")).unwrap();
        std::fs::write(dir.join("inner").join("a.bin"), vec![0_u8; 3000]).unwrap();
        let file = dir.join("b.bin");
        std::fs::write(&file, vec![0_u8; 500]).unwrap();
        assert_eq!(measure_one(&file), Size::Known(500));
        assert_eq!(measure_one(&dir.join("missing")), Size::Unknown);
        assert!(matches!(measure_one(&dir), Size::Known(bytes) if bytes >= 3000));
        let mut sizes = Sizes::measure(vec![file, dir.join("missing")]);
        for _ in 0..200 {
            if !sizes.poll() {
                break;
            }
            std::thread::sleep(std::time::Duration::from_millis(10));
        }
        assert_eq!(sizes.slots, [Size::Known(500), Size::Unknown]);
        std::fs::remove_dir_all(dir).unwrap();
    }
}
