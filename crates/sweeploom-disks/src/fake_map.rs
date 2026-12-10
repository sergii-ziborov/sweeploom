//! Deterministic cluster bins and file placements for the fake backend.

use std::path::PathBuf;

use crate::clusters::BINS;
use crate::fake_data::{GIB, MIB};
use crate::model_more::{KeepWhy, Placement, Run, SpaceClass};

type Family = (&'static str, SpaceClass, u64, u32);

const USER: SpaceClass = SpaceClass::Keep(KeepWhy::UserData);

/// Name template (`{n}` becomes the index), class, size in MiB, and how many to make.
const D_FAMILIES: [Family; 8] = [
    (
        "D:\\Projects\\sweeploom\\target\\debug\\deps\\libegui-{n}.rlib",
        SpaceClass::Easy,
        40,
        8,
    ),
    (
        "D:\\Projects\\webapp\\node_modules\\.cache\\bundle-{n}.pack",
        SpaceClass::Easy,
        120,
        6,
    ),
    (
        "D:\\Video\\2024\\clip-{n}.mp4",
        SpaceClass::Review,
        1229,
        12,
    ),
    ("D:\\Photos\\2023\\IMG_{n}.raw", USER, 60, 14),
    ("D:\\Backups\\laptop-{n}.vhdx", USER, 8192, 4),
    (
        "D:\\Downloads\\installer-{n}.iso",
        SpaceClass::Review,
        4096,
        6,
    ),
    (
        "D:\\Projects\\sweeploom\\.git\\objects\\pack\\pack-{n}.pack",
        USER,
        300,
        4,
    ),
    ("D:\\Temp\\dump-{n}.tmp", SpaceClass::Easy, 500, 6),
];

const C_FAMILIES: [Family; 6] = [
    (
        "C:\\Users\\me\\AppData\\Local\\Temp\\setup-{n}.tmp",
        SpaceClass::Easy,
        90,
        6,
    ),
    (
        "C:\\Users\\me\\AppData\\Local\\npm-cache\\_cacache\\content-{n}",
        SpaceClass::Easy,
        25,
        6,
    ),
    ("C:\\Users\\me\\Pictures\\2024\\IMG_{n}.heic", USER, 8, 6),
    (
        "C:\\Windows\\WinSxS\\amd64_component-{n}\\payload.dll",
        SpaceClass::Keep(KeepWhy::System),
        30,
        4,
    ),
    (
        "C:\\Program Files\\Editor\\resources-{n}.pak",
        SpaceClass::Keep(KeepWhy::Apps),
        180,
        4,
    ),
    (
        "C:\\Users\\me\\Downloads\\archive-{n}.zip",
        SpaceClass::Review,
        700,
        4,
    ),
];

/// A small deterministic generator (splitmix64). The fake data never changes between runs.
pub(crate) struct Rng(u64);

impl Rng {
    pub(crate) fn new(seed: u64) -> Self {
        Self(seed ^ 0x9e37_79b9_7f4a_7c15)
    }

    pub(crate) fn next(&mut self) -> u64 {
        self.0 = self.0.wrapping_add(0x9e37_79b9_7f4a_7c15);
        let mut z = self.0;
        z = (z ^ (z >> 30)).wrapping_mul(0xbf58_476d_1ce4_e5b9);
        z = (z ^ (z >> 27)).wrapping_mul(0x94d0_49bb_1331_11eb);
        z ^ (z >> 31)
    }

    /// A value in `0..n` (`n` of 0 gives 0).
    pub(crate) fn below(&mut self, n: u64) -> u64 {
        if n == 0 { 0 } else { self.next() % n }
    }
}

/// Occupancy bins for a volume of `total` bytes with `free` bytes free: the used share is
/// packed densely at the start, the free space is scattered after it with a few islands.
#[must_use]
pub fn bins(total_clusters: u64, free: u64, total: u64) -> Vec<u8> {
    let mut rng = Rng::new(total_clusters);
    let used_share = if total == 0 {
        0.0
    } else {
        1.0 - free as f64 / total as f64
    };
    let dense = (BINS as f64 * used_share) as usize;
    (0..BINS)
        .map(|bin| {
            if bin < dense {
                // Mostly full; a few partly filled bins where files were deleted.
                if rng.below(12) == 0 {
                    (120 + rng.below(100)) as u8
                } else {
                    (235 + rng.below(21)) as u8
                }
            } else if rng.below(11) == 0 {
                (20 + rng.below(160)) as u8
            } else {
                0
            }
        })
        .collect()
}

/// Placements for `letter` (`'D'` gets 60 files, 9 of them fragmented; `'C'` gets 30).
/// Other letters get none.
#[must_use]
pub fn placements(letter: char, total_clusters: u64, cluster_bytes: u32) -> Vec<Placement> {
    let (families, fragmented, dense_share): (&[Family], usize, f64) = match letter {
        'D' => (&D_FAMILIES, 9, 0.70),
        'C' => (&C_FAMILIES, 3, 0.66),
        _ => return Vec::new(),
    };
    let mut rng = Rng::new(u64::from(letter as u32) ^ total_clusters);
    let mut all: Vec<(String, SpaceClass, u64)> = Vec::new();
    for (template, class, mib, count) in families {
        for n in 1..=*count {
            let bytes = mib * MIB + rng.below(3 * MIB);
            all.push((template.replace("{n}", &format!("{n:02}")), *class, bytes));
        }
    }
    let zone = ((total_clusters as f64) * dense_share) as u64;
    // The biggest files fragment first; a fixed stride keeps the choice stable.
    let mut order: Vec<usize> = (0..all.len()).collect();
    order.sort_by_key(|&i| std::cmp::Reverse(all[i].2));
    let broken: Vec<usize> = order.into_iter().take(fragmented).collect();
    all.into_iter()
        .enumerate()
        .map(|(index, (path, class, bytes))| {
            let fragments = if broken.contains(&index) {
                9 + rng.below(380) as u32
            } else {
                1 + rng.below(6) as u32
            };
            let clusters = (bytes / u64::from(cluster_bytes.max(1))).max(1);
            Placement {
                path: PathBuf::from(path),
                bytes,
                class,
                runs: runs(&mut rng, clusters, fragments, zone.max(1)),
                fragments,
            }
        })
        .collect()
}

/// `fragments` runs (at most 512) that add up to `clusters`, scattered in `0..zone`.
fn runs(rng: &mut Rng, clusters: u64, fragments: u32, zone: u64) -> Vec<Run> {
    let shown = fragments.min(512);
    let each = (clusters / u64::from(fragments)).max(1);
    (0..shown)
        .map(|index| Run {
            lcn: if fragments == 1 || index == 0 {
                rng.below(zone.saturating_sub(each))
            } else {
                rng.below(zone)
            },
            clusters: each,
        })
        .collect()
}

/// Bytes the fake placements pretend to read: a sanity bound for tests.
pub const MAX_FAKE_FILE: u64 = 9 * GIB;

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn bins_are_dense_first_and_scattered_after() {
        let b = bins(314_572_800, 360 * GIB, 1200 * GIB);
        assert_eq!(b.len(), BINS);
        let dense = (BINS as f64 * 0.7) as usize;
        let head: u64 = b[..dense].iter().map(|&v| u64::from(v)).sum();
        let tail: u64 = b[dense..].iter().map(|&v| u64::from(v)).sum();
        assert!(head / dense as u64 > 200, "dense start");
        assert!(tail / ((BINS - dense) as u64) < 40, "sparse rest");
        assert_eq!(b, bins(314_572_800, 360 * GIB, 1200 * GIB), "deterministic");
        assert!(bins(1, 0, 0).iter().all(|&v| v == 0 || v < 200));
    }

    #[test]
    fn d_has_sixty_files_and_nine_fragmented() {
        let files = placements('D', 314_572_800, 4096);
        assert_eq!(files.len(), 60);
        assert_eq!(files.iter().filter(|p| p.fragments > 8).count(), 9);
        for file in &files {
            assert!(file.runs.len() <= 512);
            assert!(!file.runs.is_empty());
            assert!(file.runs.iter().all(|r| r.lcn < 314_572_800));
            assert!(file.bytes <= MAX_FAKE_FILE + 3 * MIB);
        }
        assert!(placements('X', 100, 4096).is_empty());
        assert_eq!(placements('C', 250_000_000, 4096).len(), 30);
    }
}
