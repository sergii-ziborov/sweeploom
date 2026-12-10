//! Plans and typed tokens for operations. Owner: D2.
//!
//! **Stub.** `plan` refuses everything until D2 lands.

use crate::model::{Disk, DiskSnapshot, Partition};
use crate::model_more::Analysis;
use crate::model_ops::{Block, OpKind, Rule, Target};
use crate::model_plan::Plan;

/// Build the dialog's plan for `op` on `target`, or the rule that refuses it.
pub fn plan(
    _snap: &DiskSnapshot,
    _op: &OpKind,
    _target: &Target,
    _analysis: Option<&Analysis>,
) -> Result<Plan, Block> {
    Err(Block {
        rule: Rule::Unsupported,
        text: "Disk changes are not available in this build yet.".to_owned(),
    })
}

/// What the user must type to confirm a destructive operation on `part`.
#[must_use]
pub fn token_for(_disk: &Disk, _part: &Partition) -> Option<String> {
    None
}
