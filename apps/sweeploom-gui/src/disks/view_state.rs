//! View state of the Disks pages: zoom path, overlays and hover. Owner: D3.
//!
//! **Stub.**

/// Zoom path, overlays and hover, kept between frames.
#[derive(Debug, Default)]
pub(crate) struct ViewState {
    easy_bytes: Option<u64>,
}

impl ViewState {
    /// Bytes classed Easy on the picked volume, once it has been scanned. Feeds the Space map badge.
    pub(crate) fn easy_bytes(&self) -> Option<u64> {
        self.easy_bytes
    }
}
