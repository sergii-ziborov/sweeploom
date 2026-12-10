//! Exclude patterns: `*`, `?`, `**`, a trailing `/` for folders only. Owner: B1.
//!
//! **Stub.** Nothing is excluded until B1 lands.

use crate::walk::RelPath;

/// True when any of `patterns` excludes `rel`.
#[must_use]
pub fn matches_exclude(_patterns: &[String], _rel: &RelPath, _is_dir: bool) -> bool {
    false
}
