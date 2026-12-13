//! Append-only chunk lists the UI clones as pointers.
//!
//! Full chunks are shared `Arc` slices and never change. The open tail chunk
//! is copied into a fresh `Arc` on every publish, so a reader never sees a
//! half-written chunk and the worker never waits on the reader.

use std::sync::Arc;

/// Anything with a time in unix milliseconds.
pub trait Timed {
    /// Unix milliseconds.
    fn at_ms(&self) -> u64;
}

/// A growing list in `chunk`-sized pieces.
pub struct ChunkBuf<T> {
    full: Vec<Arc<[T]>>,
    tail: Vec<T>,
    chunk: usize,
}

impl<T: Clone + Timed> ChunkBuf<T> {
    /// An empty list with `chunk` items per chunk.
    #[must_use]
    pub fn new(chunk: usize) -> Self {
        Self {
            full: Vec::new(),
            tail: Vec::with_capacity(chunk),
            chunk,
        }
    }

    /// Append. The newest item always stays in the open tail.
    pub fn push(&mut self, item: T) {
        if self.tail.len() >= self.chunk {
            let sealed: Arc<[T]> = Arc::from(std::mem::take(&mut self.tail));
            self.full.push(sealed);
        }
        self.tail.push(item);
    }

    /// Change the newest item, if there is one.
    pub fn last_mut(&mut self) -> Option<&mut T> {
        self.tail.last_mut()
    }

    /// The open tail, newest last.
    #[must_use]
    pub fn tail(&self) -> &[T] {
        &self.tail
    }

    /// Mutable open tail, for bumping a count on a recent item.
    pub fn tail_mut(&mut self) -> &mut [T] {
        &mut self.tail
    }

    /// Items held.
    #[must_use]
    pub fn len(&self) -> usize {
        self.full.iter().map(|chunk| chunk.len()).sum::<usize>() + self.tail.len()
    }

    /// True when nothing is held.
    #[must_use]
    pub fn is_empty(&self) -> bool {
        self.full.is_empty() && self.tail.is_empty()
    }

    /// Drop whole front chunks that end before `ms`.
    pub fn drop_before(&mut self, ms: u64) {
        let keep = self
            .full
            .iter()
            .position(|chunk| chunk.last().is_none_or(|last| last.at_ms() >= ms))
            .unwrap_or(self.full.len());
        self.full.drain(..keep);
    }

    /// Drop whole front chunks until at most `max` items remain.
    pub fn cap_len(&mut self, max: usize) {
        while self.len() > max && !self.full.is_empty() {
            self.full.remove(0);
        }
    }

    /// The chunk list the UI reads: full chunks plus a copy of the tail.
    #[must_use]
    pub fn published(&self) -> Vec<Arc<[T]>> {
        let mut out = self.full.clone();
        if !self.tail.is_empty() {
            out.push(Arc::from(self.tail.clone()));
        }
        out
    }

    /// Forget everything.
    pub fn clear(&mut self) {
        self.full = Vec::new();
        self.tail = Vec::new();
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[derive(Clone)]
    struct Item(u64);
    impl Timed for Item {
        fn at_ms(&self) -> u64 {
            self.0
        }
    }

    #[test]
    fn full_chunks_are_shared_and_the_tail_is_copied() {
        let mut list = ChunkBuf::new(4);
        for n in 0..10 {
            list.push(Item(n));
        }
        let first = list.published();
        list.push(Item(10));
        let second = list.published();
        assert_eq!(first.len(), 3);
        assert!(Arc::ptr_eq(&first[0], &second[0]));
        assert!(!Arc::ptr_eq(&first[2], &second[2]));
        assert_eq!(list.len(), 11);
    }

    #[test]
    fn eviction_drops_whole_front_chunks_only() {
        let mut list = ChunkBuf::new(4);
        for n in 0..12 {
            list.push(Item(n));
        }
        list.drop_before(5);
        assert_eq!(list.len(), 8);
        list.cap_len(5);
        assert_eq!(list.len(), 4);
        assert_eq!(list.last_mut().map(|item| item.0), Some(11));
    }
}
