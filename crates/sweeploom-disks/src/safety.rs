//! Safety rule table: which operation is allowed on which spot. Owner: D2.
//!
//! **Stub.** Every operation is allowed until D2 lands the table of section 7.1 of the spec.

use crate::model_more::Analysis;
use crate::model_ops::{Allow, Check, OpClass, Spot};
use crate::model_volume::HostFacts;

/// What the table says about `op` on `spot`. The most restrictive rule wins.
#[must_use]
pub fn allowed(
    _op: OpClass,
    _spot: &Spot<'_>,
    _host: &HostFacts,
    _analysis: Option<&Analysis>,
) -> Allow {
    Allow::Yes
}

/// Every rule that applies to `op` on `spot`, passing or failing, for the dialog's checks list.
#[must_use]
pub fn checks(_op: OpClass, _spot: &Spot<'_>, _host: &HostFacts) -> Vec<Check> {
    Vec::new()
}
