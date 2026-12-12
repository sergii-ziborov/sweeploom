//! Generic netlink encoding and parsing (`nlmsghdr` 16 bytes, `genlmsghdr` 4, `nlattr` 4-aligned,
//! nested). Pure safe Rust and cfg-free: every OS runs these tests. The socket glue is in
//! `linux.rs`.

/// `nlmsghdr` length.
pub(crate) const NLMSG_HDRLEN: usize = 16;
/// `genlmsghdr` length.
pub(crate) const GENL_HDRLEN: usize = 4;
/// `nlattr` header length.
const NLA_HDRLEN: usize = 4;
/// An error or an acknowledgement.
pub(crate) const NLMSG_ERROR: u16 = 2;
/// The end of a dump.
pub(crate) const NLMSG_DONE: u16 = 3;
/// A request.
pub(crate) const NLM_F_REQUEST: u16 = 1;
/// Ask for an acknowledgement.
pub(crate) const NLM_F_ACK: u16 = 4;
/// A dump (`NLM_F_ROOT | NLM_F_MATCH`).
pub(crate) const NLM_F_DUMP: u16 = 0x300;
/// The kind bits of `nla_type` (nested and byte-order flags masked off).
const NLA_TYPE_MASK: u16 = 0x3FFF;
/// The nested flag.
#[cfg_attr(not(test), allow(dead_code))]
const NLA_F_NESTED: u16 = 0x8000;

/// Round up to 4 bytes.
pub(crate) const fn align(len: usize) -> usize {
    (len + 3) & !3
}

/// One netlink message.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(crate) struct Msg<'a> {
    /// `nlmsg_type`: a family id, `NLMSG_ERROR` or `NLMSG_DONE`.
    pub kind: u16,
    /// `nlmsg_flags`.
    pub flags: u16,
    /// `nlmsg_seq`.
    pub seq: u32,
    /// What follows the header.
    pub payload: &'a [u8],
}

fn u16_at(buf: &[u8], at: usize) -> Option<u16> {
    Some(u16::from_ne_bytes(buf.get(at..at + 2)?.try_into().ok()?))
}

fn u32_at(buf: &[u8], at: usize) -> Option<u32> {
    Some(u32::from_ne_bytes(buf.get(at..at + 4)?.try_into().ok()?))
}

/// The messages of one `recv`. Stops at a truncated message.
pub(crate) fn messages(mut buf: &[u8]) -> Vec<Msg<'_>> {
    let mut out = Vec::new();
    while buf.len() >= NLMSG_HDRLEN {
        let Some(len) = u32_at(buf, 0).and_then(|l| usize::try_from(l).ok()) else {
            break;
        };
        if len < NLMSG_HDRLEN || len > buf.len() {
            break;
        }
        out.push(Msg {
            kind: u16_at(buf, 4).unwrap_or(0),
            flags: u16_at(buf, 6).unwrap_or(0),
            seq: u32_at(buf, 8).unwrap_or(0),
            payload: &buf[NLMSG_HDRLEN..len],
        });
        buf = buf.get(align(len)..).unwrap_or(&[]);
    }
    out
}

/// The error code of an `NLMSG_ERROR` payload: 0 is an acknowledgement, negative an errno.
pub(crate) fn error_code(payload: &[u8]) -> Option<i32> {
    Some(i32::from_ne_bytes(payload.get(..4)?.try_into().ok()?))
}

/// A generic netlink payload.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(crate) struct Genl<'a> {
    /// Command.
    pub cmd: u8,
    /// Attributes.
    pub attrs: &'a [u8],
}

/// Split a payload into the generic header and the attributes.
pub(crate) fn genl(payload: &[u8]) -> Option<Genl<'_>> {
    Some(Genl {
        cmd: *payload.first()?,
        attrs: payload.get(GENL_HDRLEN..)?,
    })
}

/// The attributes of a buffer, `(kind, body)`. Stops at a truncated attribute.
pub(crate) fn attrs(mut buf: &[u8]) -> Vec<(u16, &[u8])> {
    let mut out = Vec::new();
    while buf.len() >= NLA_HDRLEN {
        let len = usize::from(u16_at(buf, 0).unwrap_or(0));
        let kind = u16_at(buf, 2).unwrap_or(0) & NLA_TYPE_MASK;
        if len < NLA_HDRLEN || len > buf.len() {
            break;
        }
        out.push((kind, &buf[NLA_HDRLEN..len]));
        buf = buf.get(align(len)..).unwrap_or(&[]);
    }
    out
}

/// The first attribute of a kind.
pub(crate) fn attr(buf: &[u8], kind: u16) -> Option<&[u8]> {
    attrs(buf)
        .into_iter()
        .find(|(k, _)| *k == kind)
        .map(|(_, b)| b)
}

/// A `u16` attribute body.
pub(crate) fn as_u16(body: &[u8]) -> Option<u16> {
    u16_at(body, 0)
}

/// A `u32` attribute body.
pub(crate) fn as_u32(body: &[u8]) -> Option<u32> {
    u32_at(body, 0)
}

/// A NUL-terminated string attribute body.
pub(crate) fn as_str(body: &[u8]) -> String {
    let end = body.iter().position(|b| *b == 0).unwrap_or(body.len());
    String::from_utf8_lossy(&body[..end]).into_owned()
}

/// Builds one generic netlink message.
#[derive(Clone, Debug)]
pub(crate) struct Builder {
    buf: Vec<u8>,
}

impl Builder {
    /// A message of `kind` (the family) with a generic header for `cmd`.
    pub(crate) fn new(kind: u16, flags: u16, seq: u32, cmd: u8, version: u8) -> Self {
        let mut buf = Vec::with_capacity(64);
        buf.extend_from_slice(&0u32.to_ne_bytes());
        buf.extend_from_slice(&kind.to_ne_bytes());
        buf.extend_from_slice(&flags.to_ne_bytes());
        buf.extend_from_slice(&seq.to_ne_bytes());
        buf.extend_from_slice(&0u32.to_ne_bytes());
        buf.extend_from_slice(&[cmd, version, 0, 0]);
        Self { buf }
    }

    /// Append one attribute.
    pub(crate) fn bytes(&mut self, kind: u16, body: &[u8]) -> &mut Self {
        let len = u16::try_from(NLA_HDRLEN + body.len()).unwrap_or(u16::MAX);
        self.buf.extend_from_slice(&len.to_ne_bytes());
        self.buf.extend_from_slice(&kind.to_ne_bytes());
        self.buf.extend_from_slice(body);
        self.buf.resize(align(self.buf.len()), 0);
        self
    }

    /// A `u16` attribute.
    #[cfg_attr(not(test), allow(dead_code))]
    pub(crate) fn u16(&mut self, kind: u16, value: u16) -> &mut Self {
        self.bytes(kind, &value.to_ne_bytes())
    }

    /// A `u32` attribute.
    pub(crate) fn u32(&mut self, kind: u16, value: u32) -> &mut Self {
        self.bytes(kind, &value.to_ne_bytes())
    }

    /// A NUL-terminated string attribute.
    pub(crate) fn str(&mut self, kind: u16, value: &str) -> &mut Self {
        let mut body = value.as_bytes().to_vec();
        body.push(0);
        self.bytes(kind, &body)
    }

    /// A flag attribute (no body).
    #[cfg_attr(not(test), allow(dead_code))]
    pub(crate) fn flag(&mut self, kind: u16) -> &mut Self {
        self.bytes(kind, &[])
    }

    /// A nested attribute whose body `fill` writes.
    #[cfg_attr(not(test), allow(dead_code))]
    pub(crate) fn nest(&mut self, kind: u16, fill: impl FnOnce(&mut Self)) -> &mut Self {
        let start = self.buf.len();
        self.buf.extend_from_slice(&[0, 0]);
        self.buf
            .extend_from_slice(&(kind | NLA_F_NESTED).to_ne_bytes());
        fill(self);
        let len = u16::try_from(self.buf.len() - start).unwrap_or(u16::MAX);
        self.buf[start..start + 2].copy_from_slice(&len.to_ne_bytes());
        self
    }

    /// The finished message, with its length.
    pub(crate) fn finish(&self) -> Vec<u8> {
        let mut out = self.buf.clone();
        let len = u32::try_from(out.len()).unwrap_or(u32::MAX);
        out[..4].copy_from_slice(&len.to_ne_bytes());
        out
    }
}

#[cfg(test)]
#[path = "../tests_nl.rs"]
mod tests;
