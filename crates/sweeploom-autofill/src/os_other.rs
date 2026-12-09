//! Stubs for operating systems without window capture or typing.

use crate::{FillError, FillRequest, Window};

/// No foreground capture on this OS.
pub fn foreground() -> Option<Window> {
    None
}

/// Typing is not available on this OS.
pub fn fill(_request: FillRequest) -> Result<(), FillError> {
    Err(FillError::Unsupported)
}

/// Never an elevation mismatch on this OS.
pub fn elevated_mismatch(_pid: u32) -> bool {
    false
}

/// Nothing to trim on this OS.
pub fn trim_memory() {}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn everything_is_inert() {
        assert!(foreground().is_none());
        assert!(!elevated_mismatch(1));
        trim_memory();
    }
}
