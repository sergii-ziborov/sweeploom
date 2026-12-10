//! Layout fingerprint shared by the GUI and the helper. Owner: D2.
//!
//! **Stub.** D2 implements FNV-1a 64 over the canonical text of section 6.5 of the spec.

use crate::model::Disk;

/// Hex fingerprint (16 characters) of one disk's layout. Free and used bytes are not part of it.
#[must_use]
pub fn of_disk(_disk: &Disk) -> String {
    String::new()
}
