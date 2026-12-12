//! Processor topology and caches from the `GetLogicalProcessorInformationEx(RelationAll)` buffer.
//! Pure parser: records are `Relationship u32, Size u32` followed by the relationship body.

use std::collections::BTreeMap;

use crate::{CacheInfo, CacheKind, CpuStatic};

const CORE: u32 = 0;
const NUMA: u32 = 1;
const CACHE: u32 = 2;
const PACKAGE: u32 = 3;

fn u16_at(b: &[u8], at: usize) -> Option<u16> {
    Some(u16::from_le_bytes([*b.get(at)?, *b.get(at + 1)?]))
}

fn u32_at(b: &[u8], at: usize) -> Option<u32> {
    let s = b.get(at..at + 4)?;
    Some(u32::from_le_bytes([s[0], s[1], s[2], s[3]]))
}

fn u64_at(b: &[u8], at: usize) -> Option<u64> {
    Some(u64::from_le_bytes(b.get(at..at + 8)?.try_into().ok()?))
}

/// Logical processors in the group masks that start at `at`.
fn logical(record: &[u8], count_at: usize) -> u32 {
    let groups = usize::from(u16_at(record, count_at).unwrap_or(0));
    (0..groups)
        .filter_map(|g| u64_at(record, count_at + 2 + g * 16))
        .map(u64::count_ones)
        .sum()
}

/// Topology and caches. `model`, `vendor` and `arch` are left for the caller.
#[must_use]
pub fn parse(buffer: &[u8]) -> CpuStatic {
    let mut info = CpuStatic::default();
    let mut classes: Vec<u8> = Vec::new();
    let mut caches: BTreeMap<(u8, u8, u32), CacheInfo> = BTreeMap::new();
    let mut numa = 0_u32;
    let mut at = 0;
    while let (Some(kind), Some(size)) = (u32_at(buffer, at), u32_at(buffer, at + 4)) {
        let size = size as usize;
        if size < 8 || at + size > buffer.len() {
            break;
        }
        let record = &buffer[at..at + size];
        match kind {
            CORE => {
                info.physical_cores += 1;
                info.logical_cores += logical(record, 30).max(1);
                classes.push(record.get(9).copied().unwrap_or(0));
            }
            PACKAGE => info.packages += 1,
            NUMA => numa += 1,
            CACHE => cache(record, &mut caches),
            _ => {}
        }
        at += size;
    }
    let (lo, hi) = (classes.iter().min(), classes.iter().max());
    if let (Some(lo), Some(hi)) = (lo, hi)
        && lo != hi
    {
        let count = |class: u8| u32::try_from(classes.iter().filter(|c| **c == class).count()).ok();
        info.performance_cores = count(*hi);
        info.efficiency_cores = count(*lo);
    }
    info.numa_nodes = (numa > 0).then_some(numa);
    info.caches = caches.into_values().collect();
    info
}

/// Count one cache record, merging identical ones.
fn cache(record: &[u8], caches: &mut BTreeMap<(u8, u8, u32), CacheInfo>) {
    let (Some(level), Some(ways), Some(line), Some(size), Some(kind)) = (
        record.get(8).copied(),
        record.get(9).copied(),
        u16_at(record, 10),
        u32_at(record, 12),
        u32_at(record, 16),
    ) else {
        return;
    };
    let kind = match kind {
        0 => CacheKind::Unified,
        1 => CacheKind::Instruction,
        2 => CacheKind::Data,
        _ => return,
    };
    let size_kib = size / 1024;
    let slot = match kind {
        CacheKind::Unified => 0,
        CacheKind::Instruction => 1,
        CacheKind::Data => 2,
    };
    caches
        .entry((level, slot, size_kib))
        .and_modify(|c| c.count += 1)
        .or_insert(CacheInfo {
            level,
            kind,
            size_kib,
            count: 1,
            ways: (ways != 0 && ways != 0xFF).then_some(ways),
            line_bytes: (line != 0).then_some(line),
        });
}

#[cfg(test)]
mod tests {
    use super::*;

    fn core(class: u8, mask: u64) -> Vec<u8> {
        let mut r = vec![0_u8; 48];
        r[0..4].copy_from_slice(&CORE.to_le_bytes());
        r[4..8].copy_from_slice(&48_u32.to_le_bytes());
        r[9] = class;
        r[30..32].copy_from_slice(&1_u16.to_le_bytes());
        r[32..40].copy_from_slice(&mask.to_le_bytes());
        r
    }

    fn cache_rec(level: u8, kind: u32, kib: u32) -> Vec<u8> {
        let mut r = vec![0_u8; 56];
        r[0..4].copy_from_slice(&CACHE.to_le_bytes());
        r[4..8].copy_from_slice(&56_u32.to_le_bytes());
        r[8] = level;
        r[9] = 12;
        r[10..12].copy_from_slice(&64_u16.to_le_bytes());
        r[12..16].copy_from_slice(&(kib * 1024).to_le_bytes());
        r[16..20].copy_from_slice(&kind.to_le_bytes());
        r
    }

    fn simple(kind: u32) -> Vec<u8> {
        let mut r = vec![0_u8; 16];
        r[0..4].copy_from_slice(&kind.to_le_bytes());
        r[4..8].copy_from_slice(&16_u32.to_le_bytes());
        r
    }

    #[test]
    fn a_hybrid_cpu_gives_p_and_e_cores_threads_and_merged_caches() {
        let mut buf = simple(PACKAGE);
        buf.extend(simple(NUMA));
        buf.extend(core(1, 0b11));
        buf.extend(core(1, 0b1100));
        for bit in 4..8 {
            buf.extend(core(0, 1 << bit));
        }
        buf.extend(cache_rec(1, 2, 48));
        buf.extend(cache_rec(1, 2, 48));
        buf.extend(cache_rec(3, 0, 24_576));
        let info = parse(&buf);
        assert_eq!(
            (info.packages, info.physical_cores, info.logical_cores),
            (1, 6, 8)
        );
        assert_eq!(
            (info.performance_cores, info.efficiency_cores),
            (Some(2), Some(4))
        );
        assert_eq!(info.numa_nodes, Some(1));
        assert_eq!(info.cache_total_kib(1), 96);
        assert_eq!(info.cache_total_kib(3), 24_576);
        assert_eq!(info.caches[0].ways, Some(12));
    }

    #[test]
    fn a_uniform_cpu_has_no_hybrid_split_and_garbage_stops_cleanly() {
        let mut buf = core(0, 1);
        buf.extend(core(0, 2));
        let info = parse(&buf);
        assert_eq!(info.performance_cores, None);
        assert_eq!(parse(&[1, 2, 3]), CpuStatic::default());
        let mut bad = core(0, 1);
        bad[4..8].copy_from_slice(&999_u32.to_le_bytes());
        assert_eq!(parse(&bad).physical_cores, 0);
    }
}
