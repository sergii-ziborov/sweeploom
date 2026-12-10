//! The path rule table behind `ease::classify`. Owner: D3.
//!
//! **Stub.** The Windows, macOS and Linux tables of section 8 of the spec land here.

use std::path::Path;

use crate::model_more::SpaceClass;
use crate::model_volume::Platform;

/// Class and reason of the first rule that matches `path`, if any.
#[must_use]
pub fn rule_for(_platform: Platform, _path: &Path) -> Option<(SpaceClass, &'static str)> {
    None
}
