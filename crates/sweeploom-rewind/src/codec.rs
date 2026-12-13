//! Frame encoding. A frame is held as a [`State`] (numbers and dictionary
//! ids, no strings) and written as its difference from the frame before it.
//! A keyframe is the difference from an empty state, so one code path writes
//! and reads both, and a keyframe carries every value absolute.
//!
//! ```text
//! frame    := head procs sessions
//! head     := Δat_ns flags Δcpu Δmem_used Δmem_avail Δswap_used Δtotal_rss
//!             n_cores core_pct* meters [rx f32] [tx f32] [Δgpu] [fixed]
//! sessions := shapes_changed [n shape_id*] n_changed (slot class est last)*
//! ```
//!
//! Processes and flows are in `codec_proc.rs` and `codec_flow.rs`.

use sweeploom_core::ProcessKey;

use crate::codec_proc::{Proc, decode_procs, encode_procs};
use crate::varint::{Reader, put_d, put_f32, put_u};

/// Header flag: a light sample.
pub(crate) const LIGHT: u8 = 1;
/// Header flag: taken while hidden in the tray.
pub(crate) const HIDDEN: u8 = 2;

const RX: u64 = 1;
const TX: u64 = 2;
const GPU: u64 = 4;
const FIXED: u64 = 8;

/// Host facts that almost never change: written in keyframes and on change.
#[derive(Clone, Copy, Default, PartialEq)]
pub(crate) struct Fixed {
    /// KiB.
    pub mem_total: u64,
    /// KiB.
    pub swap_total: u64,
    /// Physical cores plus one; 0 when unknown.
    pub physical: u64,
    /// Performance and efficiency cores.
    pub split: Option<(u64, u64)>,
}

/// Whole-machine values of one frame.
#[derive(Clone, Default, PartialEq)]
pub(crate) struct Head {
    /// Unix nanoseconds.
    pub at_ns: u64,
    /// [`LIGHT`] and [`HIDDEN`].
    pub flags: u8,
    /// CPU percent times 100.
    pub cpu: u64,
    /// KiB.
    pub mem_used: u64,
    /// KiB.
    pub mem_avail: u64,
    /// KiB.
    pub swap_used: u64,
    /// KiB.
    pub total_rss: u64,
    /// Per-core percent, rounded.
    pub cores: Vec<u8>,
    /// Receive bytes per second.
    pub rx: Option<f32>,
    /// Transmit bytes per second.
    pub tx: Option<f32>,
    /// GPU percent times 100.
    pub gpu: Option<u64>,
    /// Rarely changing facts.
    pub fixed: Fixed,
}

/// The UI's score of one session slot, as numbers.
#[derive(Clone, Copy, Default, PartialEq)]
pub(crate) struct Score {
    /// Palette id of (activity, recommendation).
    pub class: u32,
    /// Estimated reclaimable bytes.
    pub est: u64,
    /// Last activity, unix ns plus one; 0 when unknown.
    pub last: u64,
}

/// One frame as numbers and ids.
#[derive(Clone, Default)]
pub(crate) struct State {
    pub head: Head,
    pub procs: Vec<Proc>,
    /// Shape ids, in the frame's session order.
    pub shapes: Vec<u32>,
    /// One per shape.
    pub scores: Vec<Score>,
}

/// Write `next` as the difference from `prev` (an empty state for a keyframe).
pub(crate) fn encode(prev: &State, next: &State, out: &mut Vec<u8>) {
    encode_head(&prev.head, &next.head, out);
    encode_procs(&prev.procs, &next.procs, out);
    encode_sessions(prev, next, out);
}

/// Apply one encoded frame to `state`. False when the bytes were damaged.
pub(crate) fn decode(
    r: &mut Reader<'_>,
    state: &mut State,
    key_of: &dyn Fn(u32) -> ProcessKey,
) -> bool {
    decode_head(r, &mut state.head);
    decode_procs(r, &mut state.procs, key_of);
    decode_sessions(r, state);
    !r.bad
}

pub(crate) fn encode_head(prev: &Head, next: &Head, out: &mut Vec<u8>) {
    put_d(out, prev.at_ns, next.at_ns);
    put_u(out, u64::from(next.flags));
    for (a, b) in [
        (prev.cpu, next.cpu),
        (prev.mem_used, next.mem_used),
        (prev.mem_avail, next.mem_avail),
        (prev.swap_used, next.swap_used),
        (prev.total_rss, next.total_rss),
    ] {
        put_d(out, a, b);
    }
    put_u(out, next.cores.len() as u64);
    out.extend_from_slice(&next.cores);
    let fixed = prev.fixed != next.fixed || prev.at_ns == 0;
    let bit = |on: bool, bit: u64| if on { bit } else { 0 };
    let meters = bit(next.rx.is_some(), RX)
        | bit(next.tx.is_some(), TX)
        | bit(next.gpu.is_some(), GPU)
        | bit(fixed, FIXED);
    put_u(out, meters);
    if let Some(rx) = next.rx {
        put_f32(out, rx);
    }
    if let Some(tx) = next.tx {
        put_f32(out, tx);
    }
    if let Some(gpu) = next.gpu {
        put_d(out, prev.gpu.unwrap_or(0), gpu);
    }
    if fixed {
        let f = &next.fixed;
        put_u(out, f.mem_total);
        put_u(out, f.swap_total);
        put_u(out, f.physical);
        match f.split {
            Some((p, e)) => {
                put_u(out, 1);
                put_u(out, p);
                put_u(out, e);
            }
            None => put_u(out, 0),
        }
    }
}

/// Apply an encoded header to `head`. Used alone by the tail walk, which
/// then skips the rest of the frame.
pub(crate) fn decode_head(r: &mut Reader<'_>, head: &mut Head) {
    head.at_ns = r.d(head.at_ns);
    head.flags = u8::try_from(r.u()).unwrap_or(0);
    for value in [
        &mut head.cpu,
        &mut head.mem_used,
        &mut head.mem_avail,
        &mut head.swap_used,
        &mut head.total_rss,
    ] {
        *value = r.d(*value);
    }
    let cores = r.index(4097);
    head.cores.clear();
    head.cores.extend((0..cores).map(|_| r.byte()));
    let meters = r.u();
    head.rx = (meters & RX != 0).then(|| r.f32());
    head.tx = (meters & TX != 0).then(|| r.f32());
    head.gpu = (meters & GPU != 0).then(|| r.d(head.gpu.unwrap_or(0)));
    if meters & FIXED != 0 {
        head.fixed = Fixed {
            mem_total: r.u(),
            swap_total: r.u(),
            physical: r.u(),
            split: (r.u() == 1).then(|| (r.u(), r.u())),
        };
    }
}

fn encode_sessions(prev: &State, next: &State, out: &mut Vec<u8>) {
    let same = prev.shapes == next.shapes;
    if same {
        put_u(out, 0);
    } else {
        put_u(out, 1);
        put_u(out, next.shapes.len() as u64);
        for id in &next.shapes {
            put_u(out, u64::from(*id));
        }
    }
    let base = |slot: usize| {
        if same {
            prev.scores.get(slot).copied().unwrap_or_default()
        } else {
            Score::default()
        }
    };
    let changed: Vec<usize> = (0..next.scores.len())
        .filter(|&slot| base(slot) != next.scores[slot])
        .collect();
    put_u(out, changed.len() as u64);
    for slot in changed {
        let score = next.scores[slot];
        put_u(out, slot as u64);
        put_u(out, u64::from(score.class));
        put_u(out, score.est);
        put_u(out, score.last);
    }
}

fn decode_sessions(r: &mut Reader<'_>, state: &mut State) {
    if r.u() == 1 {
        let n = r.index(1 << 20);
        state.shapes = (0..n).map(|_| r.u32()).collect();
        state.scores = vec![Score::default(); n];
    }
    let changed = r.index(state.scores.len() + 1);
    for _ in 0..changed {
        let slot = r.index(state.scores.len());
        let score = Score {
            class: r.u32(),
            est: r.u(),
            last: r.u(),
        };
        if let Some(target) = state.scores.get_mut(slot) {
            *target = score;
        }
    }
}
