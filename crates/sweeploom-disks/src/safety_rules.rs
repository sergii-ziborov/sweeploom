//! Reason texts and table rows for the safety rules. Owner: D2.
//!
//! **Stub.** One sentence per rule lands with the table of section 7.1 of the spec.

use crate::model_ops::Rule;

/// One sentence telling the user why `rule` refused.
#[must_use]
pub fn reason(_rule: Rule) -> &'static str {
    ""
}
