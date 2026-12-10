//! Guards inside the helper: boot sector signature, lock test, battery, virtual disk host.
//! Owner: D2.
//!
//! **Stub.** Every guard passes.

use crate::model_ops::{Block, OpClass, Target};

/// Run the guards of section 6.3 that apply to `op`.
pub fn check(_op: OpClass, _target: &Target) -> Result<(), Block> {
    Ok(())
}
