//! Merge rules for the 5-s tier. The frames of one bucket become one frame,
//! timed at the bucket's last frame:
//!
//! - a process is present only if it is in the last frame;
//! - its CPU is the mean over the frames it was present in;
//! - its disk deltas are summed; every other value is the last one;
//! - flows, sessions and scores are the last frame's;
//! - host CPU, cores and rx/tx/GPU are the mean; memory and the rest are the
//!   last frame's.
//!
//! Processes and flows that came and went inside one bucket are absent from
//! the merged frame; their events stay (they were derived before merging).

use std::collections::HashMap;

use sweeploom_core::ProcessKey;

use crate::codec::State;
use crate::codec_proc::{CPU, DISK_R, DISK_W};

/// Rounded mean of `sum` over `n`.
fn mean(sum: u64, n: u64) -> u64 {
    (sum + n / 2).checked_div(n).unwrap_or(0)
}

fn mean_f32(values: impl Iterator<Item = Option<f32>>) -> Option<f32> {
    let (sum, n) = values
        .flatten()
        .fold((0.0_f64, 0_u32), |(sum, n), v| (sum + f64::from(v), n + 1));
    (n > 0).then(|| (sum / f64::from(n)) as f32)
}

/// One frame for the bucket `frames` (oldest first, not empty).
pub(crate) fn merge(frames: &[State]) -> Option<State> {
    let mut out = frames.last()?.clone();
    if frames.len() == 1 {
        return Some(out);
    }
    let mut acc: HashMap<ProcessKey, [u64; 4]> = HashMap::with_capacity(out.procs.len());
    for frame in frames {
        for p in &frame.procs {
            let a = acc.entry(p.key).or_default();
            a[0] += p.v[CPU];
            a[1] += 1;
            a[2] = a[2].saturating_add(p.v[DISK_R]);
            a[3] = a[3].saturating_add(p.v[DISK_W]);
        }
    }
    for p in &mut out.procs {
        if let Some(a) = acc.get(&p.key) {
            p.v[CPU] = mean(a[0], a[1]);
            p.v[DISK_R] = a[2];
            p.v[DISK_W] = a[3];
        }
    }
    let n = frames.len() as u64;
    let head = &mut out.head;
    head.cpu = mean(frames.iter().map(|f| f.head.cpu).sum(), n);
    for (index, core) in head.cores.iter_mut().enumerate() {
        let seen = frames.iter().filter_map(|f| f.head.cores.get(index));
        let (sum, count) = seen.fold((0_u64, 0_u64), |(s, c), v| (s + u64::from(*v), c + 1));
        *core = u8::try_from(mean(sum, count)).unwrap_or(u8::MAX);
    }
    head.rx = mean_f32(frames.iter().map(|f| f.head.rx));
    head.tx = mean_f32(frames.iter().map(|f| f.head.tx));
    let gpu = mean_f32(frames.iter().map(|f| f.head.gpu.map(|g| g as f32)));
    head.gpu = gpu.map(|g| g.round() as u64);
    Some(out)
}

/// The unix 5-s bucket (or `step_ns` bucket) of a time.
pub(crate) fn bucket(at_ns: u64, step_ns: u64) -> u64 {
    at_ns / step_ns.max(1)
}
