//! Chunks: one keyframe and the deltas after it in one contiguous buffer,
//! with a small index of frame offsets, times and serials.
//!
//! Frames at the front of a chunk can be hidden (`skip`): demoted to the slow
//! tier or older than the window. They stay in the buffer, because the frames
//! after them are deltas against them, until the whole chunk goes.

use std::borrow::Cow;
use std::mem::size_of;

use sweeploom_core::ProcessKey;

use crate::codec::{Head, State, decode, decode_head, encode};
use crate::varint::Reader;

/// One keyframe and its deltas.
pub(crate) struct Chunk {
    buf: Vec<u8>,
    /// Uncompressed length when a sealed chunk is compressed.
    inflated_len: Option<usize>,
    /// Unix ns of each frame.
    pub at: Vec<u64>,
    off: Vec<u32>,
    /// Frame serial of each frame, for dictionary collection.
    pub serial: Vec<u32>,
    /// Frames hidden at the front.
    pub skip: usize,
    /// The newest frame decoded, while the chunk still takes frames.
    open: Option<State>,
}

impl Chunk {
    /// A chunk that starts with `state` as its keyframe.
    pub(crate) fn start(state: State, serial: u32) -> Self {
        let mut chunk = Self {
            buf: Vec::new(),
            inflated_len: None,
            at: Vec::new(),
            off: Vec::new(),
            serial: Vec::new(),
            skip: 0,
            open: None,
        };
        chunk.push(state, serial);
        chunk
    }

    /// Append `state` as a delta against the newest frame.
    pub(crate) fn push(&mut self, state: State, serial: u32) {
        let empty = State::default();
        let prev = self.open.as_ref().unwrap_or(&empty);
        self.off
            .push(u32::try_from(self.buf.len()).unwrap_or(u32::MAX));
        encode(prev, &state, &mut self.buf);
        self.at.push(state.head.at_ns);
        self.serial.push(serial);
        self.open = Some(state);
    }

    /// The newest frame, decoded (only while the chunk takes frames).
    pub(crate) fn newest(&self) -> Option<&State> {
        self.open.as_ref()
    }

    /// Stop taking frames and give back spare capacity.
    pub(crate) fn seal(&mut self) {
        if self.open.take().is_none() {
            return;
        }
        let compressed = miniz_oxide::deflate::compress_to_vec(&self.buf, 1);
        if compressed.len() < self.buf.len() {
            self.inflated_len = Some(self.buf.len());
            self.buf = compressed;
        }
        self.buf.shrink_to_fit();
        self.at.shrink_to_fit();
        self.off.shrink_to_fit();
        self.serial.shrink_to_fit();
    }

    fn payload(&self) -> Option<Cow<'_, [u8]>> {
        let Some(len) = self.inflated_len else {
            return Some(Cow::Borrowed(&self.buf));
        };
        let bytes = miniz_oxide::inflate::decompress_to_vec_with_limit(&self.buf, len).ok()?;
        (bytes.len() == len).then_some(Cow::Owned(bytes))
    }

    /// Frames stored, hidden ones included.
    pub(crate) fn len(&self) -> usize {
        self.at.len()
    }

    /// True when every frame is hidden.
    pub(crate) fn spent(&self) -> bool {
        self.skip >= self.len()
    }

    /// Time of the first visible frame.
    pub(crate) fn first_ns(&self) -> Option<u64> {
        self.at.get(self.skip).copied()
    }

    /// Time of the newest frame.
    pub(crate) fn last_ns(&self) -> Option<u64> {
        self.at.last().copied()
    }

    /// Index of the newest frame at or before `ns`, among visible frames.
    pub(crate) fn at_or_before(&self, ns: u64) -> Option<usize> {
        let upto = self.at.partition_point(|&at| at <= ns);
        (upto > self.skip).then(|| upto - 1)
    }

    /// Decode frames `0..=upto` in order, calling `visit` with each index and
    /// state from `from` on. False when the bytes were damaged.
    pub(crate) fn decode(
        &self,
        from: usize,
        upto: usize,
        key_of: &dyn Fn(u32) -> ProcessKey,
        visit: &mut dyn FnMut(usize, &State),
    ) -> bool {
        let mut state = State::default();
        let Some(bytes) = self.payload() else {
            return false;
        };
        let mut r = Reader::new(&bytes);
        for index in 0..=upto.min(self.len().saturating_sub(1)) {
            if !decode(&mut r, &mut state, key_of) {
                return false;
            }
            if index >= from {
                visit(index, &state);
            }
        }
        true
    }

    /// The decoded frame at `index`.
    pub(crate) fn state_at(
        &self,
        index: usize,
        key_of: &dyn Fn(u32) -> ProcessKey,
    ) -> Option<State> {
        let mut out = None;
        let ok = self.decode(index, index, key_of, &mut |_, state| {
            out = Some(state.clone())
        });
        out.filter(|_| ok)
    }

    /// Headers of frames `from..=upto`, oldest first. Reads only the headers.
    pub(crate) fn heads(&self, from: usize, upto: usize) -> Vec<Head> {
        let Some(bytes) = self.payload() else {
            return Vec::new();
        };
        let mut head = Head::default();
        let mut out = Vec::with_capacity(upto.saturating_sub(from) + 1);
        for (index, &offset) in self
            .off
            .iter()
            .enumerate()
            .take(upto.min(self.len().saturating_sub(1)) + 1)
        {
            let mut r = Reader::at(&bytes, offset as usize);
            decode_head(&mut r, &mut head);
            if r.bad {
                break;
            }
            if index >= from {
                out.push(head.clone());
            }
        }
        out
    }

    /// Heap bytes: the buffer, the index and the open frame.
    pub(crate) fn bytes(&self) -> usize {
        let open = self.open.as_ref().map_or(0, state_bytes);
        size_of::<Self>()
            + self.buf.capacity()
            + self.at.capacity() * 8
            + self.off.capacity() * 4
            + self.serial.capacity() * 4
            + open
    }
}

/// Estimated heap bytes of a decoded state.
pub(crate) fn state_bytes(state: &State) -> usize {
    let flows: usize = state.procs.iter().map(|p| p.flows.len()).sum();
    size_of::<State>()
        + state.head.cores.len()
        + state.procs.len() * size_of::<crate::codec_proc::Proc>()
        + flows * size_of::<crate::codec_flow::Flow>()
        + state.shapes.len() * 4
        + state.scores.len() * size_of::<crate::codec::Score>()
}
