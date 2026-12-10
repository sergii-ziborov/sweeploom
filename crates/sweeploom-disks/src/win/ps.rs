//! Running a fixed PowerShell template with parameters only through `SL_*` variables.
//! Owner: D2.
//!
//! **Stub.** Nothing is run.

use crate::DiskError;

/// Run `script` (a constant from `ps_scripts`) with the given environment variables.
pub fn run(_script: &str, _env: &[(&str, String)]) -> Result<(), DiskError> {
    Err(DiskError::Unsupported("stub"))
}
