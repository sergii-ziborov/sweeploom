//! LEB128 varints, zigzag for signed deltas, and a reader that never panics.
//!
//! The encoded store only reads bytes it wrote itself. A reader that runs off
//! the end returns zeros and remembers it (`bad`), so a bug shows up as a
//! failed decode instead of a panic in the middle of a frame.

/// Append `value` as an unsigned LEB128 varint.
pub(crate) fn put_u(out: &mut Vec<u8>, mut value: u64) {
    while value >= 0x80 {
        out.push((value as u8 & 0x7f) | 0x80);
        value >>= 7;
    }
    out.push(value as u8);
}

/// Append `value` zigzag-encoded: small magnitudes of either sign stay short.
pub(crate) fn put_i(out: &mut Vec<u8>, value: i64) {
    put_u(out, ((value << 1) ^ (value >> 63)) as u64);
}

/// Append the difference `next - prev` of two unsigned values.
pub(crate) fn put_d(out: &mut Vec<u8>, prev: u64, next: u64) {
    put_i(out, next.wrapping_sub(prev) as i64);
}

/// Append four raw little-endian bytes.
pub(crate) fn put_f32(out: &mut Vec<u8>, value: f32) {
    out.extend_from_slice(&value.to_bits().to_le_bytes());
}

/// Reads what the `put_*` functions wrote.
pub(crate) struct Reader<'a> {
    buf: &'a [u8],
    pos: usize,
    /// Set once a read ran past the end or a value was out of range.
    pub bad: bool,
}

impl<'a> Reader<'a> {
    pub(crate) fn new(buf: &'a [u8]) -> Self {
        Self::at(buf, 0)
    }

    /// A reader positioned at `pos`.
    pub(crate) fn at(buf: &'a [u8], pos: usize) -> Self {
        Self {
            buf,
            pos,
            bad: pos > buf.len(),
        }
    }

    /// Bytes consumed so far.
    #[cfg(test)]
    pub(crate) fn pos(&self) -> usize {
        self.pos
    }

    pub(crate) fn u(&mut self) -> u64 {
        let mut value = 0_u64;
        let mut shift = 0;
        loop {
            let Some(&byte) = self.buf.get(self.pos) else {
                self.bad = true;
                return 0;
            };
            self.pos += 1;
            value |= u64::from(byte & 0x7f) << shift;
            if byte & 0x80 == 0 {
                return value;
            }
            shift += 7;
            if shift > 63 {
                self.bad = true;
                return 0;
            }
        }
    }

    /// An unsigned value that must fit in `u32`.
    pub(crate) fn u32(&mut self) -> u32 {
        let value = self.u();
        u32::try_from(value).unwrap_or_else(|_| {
            self.bad = true;
            0
        })
    }

    /// An index or count that must stay below `limit`.
    pub(crate) fn index(&mut self, limit: usize) -> usize {
        let value = self.u();
        match usize::try_from(value) {
            Ok(index) if index < limit => index,
            _ => {
                self.bad = true;
                0
            }
        }
    }

    /// One raw byte.
    pub(crate) fn byte(&mut self) -> u8 {
        let Some(&byte) = self.buf.get(self.pos) else {
            self.bad = true;
            return 0;
        };
        self.pos += 1;
        byte
    }

    pub(crate) fn i(&mut self) -> i64 {
        let raw = self.u();
        ((raw >> 1) as i64) ^ -((raw & 1) as i64)
    }

    /// `prev` plus a delta written by [`put_d`].
    pub(crate) fn d(&mut self, prev: u64) -> u64 {
        prev.wrapping_add(self.i() as u64)
    }

    pub(crate) fn f32(&mut self) -> f32 {
        let Some(bytes) = self.buf.get(self.pos..self.pos.saturating_add(4)) else {
            self.bad = true;
            return 0.0;
        };
        self.pos += 4;
        let mut raw = [0_u8; 4];
        raw.copy_from_slice(bytes);
        f32::from_bits(u32::from_le_bytes(raw))
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn every_width_round_trips() {
        let values = [
            0,
            1,
            127,
            128,
            300,
            16_383,
            16_384,
            u64::from(u32::MAX),
            u64::MAX,
        ];
        let signed = [0_i64, -1, 1, -64, 64, i64::MIN, i64::MAX];
        let mut out = Vec::new();
        for value in values {
            put_u(&mut out, value);
        }
        for value in signed {
            put_i(&mut out, value);
        }
        put_d(&mut out, 10, 3);
        put_d(&mut out, 3, u64::MAX);
        put_f32(&mut out, -1.25);
        let mut reader = Reader::new(&out);
        for value in values {
            assert_eq!(reader.u(), value);
        }
        for value in signed {
            assert_eq!(reader.i(), value);
        }
        assert_eq!(reader.d(10), 3);
        assert_eq!(reader.d(3), u64::MAX);
        assert_eq!(reader.f32().to_bits(), (-1.25_f32).to_bits());
        assert!(!reader.bad);
        assert_eq!(reader.pos(), out.len());
    }

    #[test]
    fn small_values_are_one_byte_and_overruns_are_flagged() {
        let mut out = Vec::new();
        put_u(&mut out, 127);
        put_i(&mut out, -64);
        assert_eq!(out.len(), 2);
        let mut reader = Reader::new(&out[..1]);
        reader.u();
        assert!(!reader.bad);
        reader.u();
        assert!(reader.bad);
        let mut reader = Reader::new(&[0x80, 0x80]);
        assert_eq!(reader.u(), 0);
        assert!(reader.bad);
        let mut reader = Reader::new(&[5]);
        assert_eq!(reader.index(5), 0);
        assert!(reader.bad);
        let mut reader = Reader::new(&[1, 2, 3]);
        reader.f32();
        assert!(reader.bad);
    }
}
