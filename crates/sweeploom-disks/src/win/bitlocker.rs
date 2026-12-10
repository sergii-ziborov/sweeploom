//! BitLocker state from the shell property, without admin. Owner: D1.
//!
//! **Stub.**

use crate::model_volume::BitLocker;

/// State per lettered volume. One PowerShell read per call, 5 s timeout.
#[must_use]
pub fn read(_letters: &[char]) -> Vec<(char, BitLocker)> {
    Vec::new()
}
