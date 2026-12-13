//! Process part of the frame codec.
//!
//! The recorded order is kept. Usually the processes that stay keep their
//! relative order, and new ones are inserted somewhere:
//!
//! ```text
//! procs := 0 n_gone Δgone_index* n_new (Δposition proc_delta)* changed_bitmap proc_delta*
//!        | 1 n proc_delta*            -- survivors reordered: every process anew
//! proc_delta := mask [Δsid] Δfield* [flows]
//! ```
//!
//! A new process is the difference from a blank one, so it carries every
//! value absolute.

use std::collections::HashMap;

use sweeploom_core::ProcessKey;

use crate::codec_flow::{self, Flow};
use crate::varint::{Reader, put_d, put_u};

/// Fields of [`Dyn`].
pub(crate) const CPU: usize = 0;
pub(crate) const RSS: usize = 1;
pub(crate) const VIRT: usize = 2;
pub(crate) const ACC: usize = 3;
pub(crate) const DISK_R: usize = 4;
pub(crate) const DISK_W: usize = 5;
pub(crate) const OBS_RX: usize = 6;
pub(crate) const OBS_TX: usize = 7;
/// Bits: connections available, byte rate available, truncated, session set.
pub(crate) const NET: usize = 8;
/// 0 when derived from the flows, else a legacy id plus one.
pub(crate) const LEGACY: usize = 9;
/// 0 for none, else a project id plus one.
pub(crate) const PROJECT: usize = 10;
pub(crate) const SESSION: usize = 11;
/// Number of fields.
pub(crate) const FIELDS: usize = 12;

const SID: u64 = 1 << FIELDS;
const FLOWS: u64 = 1 << (FIELDS + 1);

/// Per-frame numbers of one process.
pub(crate) type Dyn = [u64; FIELDS];

/// One process of a frame.
#[derive(Clone, PartialEq)]
pub(crate) struct Proc {
    /// Identity, from the dictionary entry.
    pub key: ProcessKey,
    /// Dictionary id of the static part.
    pub sid: u32,
    /// Per-frame numbers.
    pub v: Dyn,
    /// Sockets, in the recorded order.
    pub flows: Vec<Flow>,
}

impl Proc {
    fn blank(key: ProcessKey) -> Self {
        Self {
            key,
            sid: 0,
            v: [0; FIELDS],
            flows: Vec::new(),
        }
    }
}

pub(crate) fn encode_procs(prev: &[Proc], next: &[Proc], out: &mut Vec<u8>) {
    let index: HashMap<ProcessKey, usize> =
        prev.iter().enumerate().map(|(at, p)| (p.key, at)).collect();
    let mut kept = vec![false; prev.len()];
    let mut last: Option<usize> = None;
    let mut ordered = true;
    for proc in next {
        if let Some(&at) = index.get(&proc.key) {
            if last.is_some_and(|last| at <= last) {
                ordered = false;
                break;
            }
            last = Some(at);
            kept[at] = true;
        }
    }
    if !ordered {
        put_u(out, 1);
        put_u(out, next.len() as u64);
        for proc in next {
            encode_proc(&Proc::blank(proc.key), proc, out);
        }
        return;
    }
    put_u(out, 0);
    let gone: Vec<usize> = (0..prev.len()).filter(|&at| !kept[at]).collect();
    put_u(out, gone.len() as u64);
    put_steps(out, gone.iter().copied());
    let new: Vec<usize> = (0..next.len())
        .filter(|&at| !index.contains_key(&next[at].key))
        .collect();
    put_u(out, new.len() as u64);
    let mut from = 0;
    for &at in &new {
        put_u(out, (at - from) as u64);
        from = at;
        encode_proc(&Proc::blank(next[at].key), &next[at], out);
    }
    let survivors: Vec<(&Proc, &Proc)> = next
        .iter()
        .filter_map(|proc| index.get(&proc.key).map(|&at| (&prev[at], proc)))
        .collect();
    let mut bits = vec![0_u8; survivors.len().div_ceil(8)];
    for (n, (a, b)) in survivors.iter().enumerate() {
        if a != b {
            bits[n / 8] |= 1 << (n % 8);
        }
    }
    out.extend_from_slice(&bits);
    for (a, b) in survivors.into_iter().filter(|(a, b)| a != b) {
        encode_proc(a, b, out);
    }
}

fn put_steps(out: &mut Vec<u8>, values: impl Iterator<Item = usize>) {
    let mut from = 0;
    for value in values {
        put_u(out, (value - from) as u64);
        from = value;
    }
}

fn encode_proc(prev: &Proc, next: &Proc, out: &mut Vec<u8>) {
    let mut mask = 0_u64;
    for field in 0..FIELDS {
        if prev.v[field] != next.v[field] {
            mask |= 1 << field;
        }
    }
    if prev.sid != next.sid {
        mask |= SID;
    }
    if prev.flows != next.flows {
        mask |= FLOWS;
    }
    put_u(out, mask);
    if mask & SID != 0 {
        put_d(out, u64::from(prev.sid), u64::from(next.sid));
    }
    for field in (0..FIELDS).filter(|field| mask & (1 << field) != 0) {
        put_d(out, prev.v[field], next.v[field]);
    }
    if mask & FLOWS != 0 {
        codec_flow::encode(&prev.flows, &next.flows, out);
    }
}

fn decode_proc(r: &mut Reader<'_>, proc: &mut Proc) {
    let mask = r.u();
    if mask & SID != 0 {
        proc.sid = u32::try_from(r.d(u64::from(proc.sid))).unwrap_or_else(|_| {
            r.bad = true;
            0
        });
    }
    for field in (0..FIELDS).filter(|field| mask & (1 << field) != 0) {
        proc.v[field] = r.d(proc.v[field]);
    }
    if mask & FLOWS != 0 {
        codec_flow::decode(r, &mut proc.flows);
    }
}

/// A new process: decoded from a blank one, its key taken from its static id.
fn decode_new(r: &mut Reader<'_>, key_of: &dyn Fn(u32) -> ProcessKey) -> Proc {
    let mut proc = Proc::blank(ProcessKey {
        pid: 0,
        started_at_unix_ms: 0,
    });
    decode_proc(r, &mut proc);
    proc.key = key_of(proc.sid);
    proc
}

pub(crate) fn decode_procs(
    r: &mut Reader<'_>,
    procs: &mut Vec<Proc>,
    key_of: &dyn Fn(u32) -> ProcessKey,
) {
    if r.u() == 1 {
        let n = r.index(1 << 24);
        *procs = (0..n).map(|_| decode_new(r, key_of)).collect();
        return;
    }
    let gone = r.index(procs.len() + 1);
    let mut drop = vec![false; procs.len()];
    let mut at = 0;
    for _ in 0..gone {
        at += r.index(procs.len().saturating_sub(at));
        if let Some(flag) = drop.get_mut(at) {
            *flag = true;
        }
    }
    let mut flags = drop.into_iter();
    procs.retain(|_| !flags.next().unwrap_or(false));
    let new = r.index(1 << 24);
    let mut added = Vec::with_capacity(new);
    let mut position = 0;
    for _ in 0..new {
        position += r.index(1 << 24);
        added.push((position, decode_new(r, key_of)));
    }
    let bits: Vec<u8> = (0..procs.len().div_ceil(8)).map(|_| r.byte()).collect();
    for (n, proc) in procs.iter_mut().enumerate() {
        if bits[n / 8] & (1 << (n % 8)) != 0 {
            decode_proc(r, proc);
            proc.key = key_of(proc.sid);
        }
    }
    for (position, proc) in added {
        if position > procs.len() {
            r.bad = true;
            return;
        }
        procs.insert(position, proc);
    }
}
