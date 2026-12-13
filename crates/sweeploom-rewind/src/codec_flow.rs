//! Flow part of the frame codec: the sockets of one process.
//!
//! ```text
//! flows := 0 (mask [state] [Δrx] [Δtx])*      -- same sockets in the same order
//!        | 1 n (flow_id state rx tx)*         -- the list changed: all absolute
//! ```

use crate::varint::{Reader, put_d, put_u};

const STATE: u64 = 1;
const RX: u64 = 2;
const TX: u64 = 4;

/// One socket of a process in one frame.
#[derive(Clone, Copy, Default, PartialEq)]
pub(crate) struct Flow {
    /// Dictionary id of the static part.
    pub fid: u32,
    /// Palette id of the state.
    pub state: u32,
    /// Received bytes plus one; 0 when not counted.
    pub rx: u64,
    /// Sent bytes plus one; 0 when not counted.
    pub tx: u64,
}

/// `Some(bytes)` as stored: plus one, 0 for none.
pub(crate) fn count_in(bytes: Option<u64>) -> u64 {
    bytes.map_or(0, |bytes| bytes.saturating_add(1))
}

/// The stored count back.
pub(crate) fn count_out(stored: u64) -> Option<u64> {
    stored.checked_sub(1)
}

pub(crate) fn encode(prev: &[Flow], next: &[Flow], out: &mut Vec<u8>) {
    let same = prev.len() == next.len() && prev.iter().zip(next).all(|(a, b)| a.fid == b.fid);
    if same {
        put_u(out, 0);
        for (a, b) in prev.iter().zip(next) {
            let bit = |on: bool, bit: u64| if on { bit } else { 0 };
            let mask =
                bit(a.state != b.state, STATE) | bit(a.rx != b.rx, RX) | bit(a.tx != b.tx, TX);
            put_u(out, mask);
            if mask & STATE != 0 {
                put_u(out, u64::from(b.state));
            }
            if mask & RX != 0 {
                put_d(out, a.rx, b.rx);
            }
            if mask & TX != 0 {
                put_d(out, a.tx, b.tx);
            }
        }
        return;
    }
    put_u(out, 1);
    put_u(out, next.len() as u64);
    for flow in next {
        put_u(out, u64::from(flow.fid));
        put_u(out, u64::from(flow.state));
        put_u(out, flow.rx);
        put_u(out, flow.tx);
    }
}

pub(crate) fn decode(r: &mut Reader<'_>, flows: &mut Vec<Flow>) {
    if r.u() == 0 {
        for flow in flows.iter_mut() {
            let mask = r.u();
            if mask & STATE != 0 {
                flow.state = r.u32();
            }
            if mask & RX != 0 {
                flow.rx = r.d(flow.rx);
            }
            if mask & TX != 0 {
                flow.tx = r.d(flow.tx);
            }
        }
        return;
    }
    let n = r.index(1 << 20);
    flows.clear();
    flows.extend((0..n).map(|_| Flow {
        fid: r.u32(),
        state: r.u32(),
        rx: r.u(),
        tx: r.u(),
    }));
}
