//! The constant PowerShell templates, one per operation. Owner: D2.
//!
//! **Stub.** Templates never contain request data; they read `$env:SL_*` only.

/// Shared prologue: strict mode, then resolve the target disk and partition and refuse if it moved.
pub const PROLOGUE: &str = "";
