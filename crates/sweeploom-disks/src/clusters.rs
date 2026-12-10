//! Cluster bitmaps reduced to a fixed number of occupancy bins. Pure, no OS calls.
//!
//! A 2 TB volume with 4 KB clusters has a 64 MB bitmap. The reader feeds it in
//! chunks of a few megabytes to a [`Downsampler`], which keeps one counter per bin,
//! so the whole bitmap is never in memory.

use std::ops::Range;

use crate::model_more::Run;

/// Bins in a full-resolution map. The GUI rebins to the cells it can draw.
pub const BINS: usize = 16_384;

/// Bin that holds cluster `lcn` when `total` clusters are split into `bins`.
/// Clusters past the end land in the last bin.
#[must_use]
pub fn bin_of(lcn: u64, total: u64, bins: usize) -> usize {
    if total == 0 || bins == 0 {
        return 0;
    }
    let lcn = lcn.min(total - 1);
    let bin = u128::from(lcn) * bins as u128 / u128::from(total);
    (bin as usize).min(bins - 1)
}

/// First cluster of bin `bin`; `bin == bins` gives `total`.
fn bin_start(bin: usize, total: u64, bins: usize) -> u64 {
    let numer = bin as u128 * u128::from(total) + bins as u128 - 1;
    (numer / bins as u128) as u64
}

/// Ones in bits `from..to` of `bits`, least significant bit first within a byte,
/// which is the order `FSCTL_GET_VOLUME_BITMAP` uses.
fn ones_in(bits: &[u8], from: u64, to: u64) -> u64 {
    let mut count = 0;
    let mut at = from;
    while at < to && !at.is_multiple_of(8) {
        count += u64::from(bit(bits, at));
        at += 1;
    }
    while at + 8 <= to {
        count += u64::from(bits[(at / 8) as usize].count_ones());
        at += 8;
    }
    while at < to {
        count += u64::from(bit(bits, at));
        at += 1;
    }
    count
}

fn bit(bits: &[u8], at: u64) -> u8 {
    (bits[(at / 8) as usize] >> (at % 8)) & 1
}

/// Counts used clusters per bin while a bitmap streams past.
#[derive(Clone, Debug)]
pub struct Downsampler {
    total: u64,
    bins: usize,
    used: Vec<u64>,
}

impl Downsampler {
    /// A sampler for a volume of `total_clusters` split into `bins`.
    #[must_use]
    pub fn new(total_clusters: u64, bins: usize) -> Self {
        Self {
            total: total_clusters,
            bins,
            used: vec![0; bins],
        }
    }

    /// Fold in `bit_count` bits (set means used) that start at cluster `start_lcn`.
    /// Bits past the volume or past the slice are ignored.
    pub fn feed(&mut self, start_lcn: u64, bits: &[u8], bit_count: u64) {
        if self.bins == 0 || self.total == 0 {
            return;
        }
        let available = (bits.len() as u64).saturating_mul(8);
        let end = start_lcn
            .saturating_add(bit_count.min(available))
            .min(self.total);
        let mut lcn = start_lcn;
        while lcn < end {
            let bin = bin_of(lcn, self.total, self.bins);
            let stop = bin_start(bin + 1, self.total, self.bins).min(end);
            self.used[bin] += ones_in(bits, lcn - start_lcn, stop - start_lcn);
            lcn = stop;
        }
    }

    /// Occupancy of every bin, 0 (all free) to 255 (all used). A bin that holds no
    /// cluster (more bins than clusters) reads 0.
    #[must_use]
    pub fn finish(self) -> Vec<u8> {
        (0..self.bins)
            .map(|bin| {
                let clusters = bin_start(bin + 1, self.total, self.bins)
                    - bin_start(bin, self.total, self.bins);
                if clusters == 0 {
                    return 0;
                }
                let scaled = (self.used[bin].min(clusters) * 255 + clusters / 2) / clusters;
                scaled.min(255) as u8
            })
            .collect()
    }
}

/// Resample `bins` to `cells` cells by averaging, rounded to nearest. When there are
/// fewer bins than cells, each cell takes the bin under it.
#[must_use]
pub fn rebin(bins: &[u8], cells: usize) -> Vec<u8> {
    let n = bins.len();
    if cells == 0 || n == 0 {
        return vec![0; cells];
    }
    (0..cells)
        .map(|cell| {
            let lo = cell * n / cells;
            let hi = (((cell + 1) * n).div_ceil(cells)).clamp(lo + 1, n);
            let sum: usize = bins[lo..hi].iter().map(|&value| usize::from(value)).sum();
            let len = hi - lo;
            ((sum + len / 2) / len) as u8
        })
        .collect()
}

/// Cells a run of clusters covers when `total` clusters are drawn as `cells` cells.
/// An empty run, or no cells, gives an empty range.
#[must_use]
pub fn cells_of_run(run: Run, total: u64, cells: usize) -> Range<usize> {
    if cells == 0 || total == 0 || run.clusters == 0 {
        return 0..0;
    }
    let first = bin_of(run.lcn, total, cells);
    let last = bin_of(run.lcn.saturating_add(run.clusters - 1), total, cells);
    first..last + 1
}

#[cfg(test)]
mod tests {
    use super::*;

    fn run_of(bits: &[u8], count: u64, total: u64, bins: usize) -> Vec<u8> {
        let mut sampler = Downsampler::new(total, bins);
        sampler.feed(0, bits, count);
        sampler.finish()
    }

    #[test]
    fn all_free_and_all_used() {
        assert_eq!(run_of(&[0; 8], 64, 64, 4), vec![0; 4]);
        assert_eq!(run_of(&[0xff; 8], 64, 64, 4), vec![255; 4]);
    }

    #[test]
    fn alternating_bits_read_half_full() {
        let bits = [0b0101_0101; 16];
        for value in run_of(&bits, 128, 128, 8) {
            assert!((127..=128).contains(&value), "{value}");
        }
    }

    #[test]
    fn a_run_crossing_chunk_boundaries_counts_once() {
        // Clusters 10..50 used, fed in three uneven chunks that split the run and a bin.
        let mut bits = [0_u8; 16];
        for lcn in 10..50_u64 {
            bits[(lcn / 8) as usize] |= 1 << (lcn % 8);
        }
        let whole = run_of(&bits, 100, 100, 10);
        let mut sampler = Downsampler::new(100, 10);
        sampler.feed(0, &bits[0..2], 16);
        sampler.feed(16, &bits[2..5], 24);
        sampler.feed(40, &bits[5..], 60);
        assert_eq!(sampler.finish(), whole);
        assert_eq!(whole[0], 0);
        assert_eq!(whole[1], 255);
        assert_eq!(whole[4], 255);
        assert_eq!(whole[5], 0);
    }

    #[test]
    fn the_last_partial_byte_ignores_padding_bits() {
        // 10 clusters, all padding bits set: only the first 10 count.
        let bits = [0xff, 0xff];
        assert_eq!(run_of(&bits, 16, 10, 2), vec![255, 255]);
        let bits = [0b0001_1111, 0b1111_1100];
        assert_eq!(run_of(&bits, 10, 10, 2), vec![255, 0]);
    }

    #[test]
    fn more_bins_than_clusters_leave_empty_bins_at_zero() {
        let result = run_of(&[0xff], 8, 3, 8);
        assert_eq!(result.len(), 8);
        assert_eq!(result.iter().filter(|&&value| value == 255).count(), 3);
        assert_eq!(result.iter().filter(|&&value| value == 0).count(), 5);
    }

    #[test]
    fn rebin_keeps_the_mean_within_one() {
        let bins: Vec<u8> = (0..1000_u32).map(|i| (i * 7 % 256) as u8).collect();
        let mean =
            |values: &[u8]| values.iter().map(|&v| f64::from(v)).sum::<f64>() / values.len() as f64;
        for cells in [1, 7, 100, 333, 1000] {
            let cells_out = rebin(&bins, cells);
            assert_eq!(cells_out.len(), cells);
            assert!((mean(&cells_out) - mean(&bins)).abs() <= 1.0, "{cells}");
        }
        assert_eq!(rebin(&[10, 200], 4), vec![10, 10, 200, 200]);
        assert_eq!(rebin(&[], 3), vec![0; 3]);
        assert!(rebin(&[1, 2], 0).is_empty());
    }

    #[test]
    fn bin_of_edges() {
        assert_eq!(bin_of(0, 1000, 10), 0);
        assert_eq!(bin_of(999, 1000, 10), 9);
        assert_eq!(bin_of(5000, 1000, 10), 9);
        assert_eq!(bin_of(100, 1000, 10), 1);
        assert_eq!(bin_of(99, 1000, 10), 0);
        assert_eq!(bin_of(7, 0, 10), 0);
        assert_eq!(bin_of(7, 10, 0), 0);
        assert_eq!(bin_of(u64::MAX - 1, u64::MAX, BINS), BINS - 1);
    }

    #[test]
    fn cells_of_run_covers_the_cells_under_it() {
        let run = |lcn, clusters| Run { lcn, clusters };
        assert_eq!(cells_of_run(run(0, 1), 1000, 10), 0..1);
        assert_eq!(cells_of_run(run(95, 10), 1000, 10), 0..2);
        assert_eq!(cells_of_run(run(0, 1000), 1000, 10), 0..10);
        assert_eq!(cells_of_run(run(990, 50), 1000, 10), 9..10);
        assert_eq!(cells_of_run(run(5, 0), 1000, 10), 0..0);
        assert_eq!(cells_of_run(run(5, 5), 1000, 0), 0..0);
    }
}
