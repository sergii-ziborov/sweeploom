//! Exclude a window from screen capture (`SetWindowDisplayAffinity`). Owner: A2.
//!
//! **Stub.**

/// Turn capture exclusion on or off for `hwnd`. False when it could not be changed.
#[must_use]
pub fn exclude(_hwnd: isize, _on: bool) -> bool {
    false
}
