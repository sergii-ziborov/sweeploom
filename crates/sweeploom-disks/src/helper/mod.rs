//! The elevated helper entry point. Owner: D2.
//!
//! The same executable, started by the GUI through `runas` with `--disk-op <base64url>`.
//! It refuses a malformed or stale request (exit 2), serves a pipe only the GUI's user can
//! open and checks that the client is the GUI process (exit 6), re-reads the layout and
//! decides again on its own (exit 3 or 4), takes the machine-wide mutex, runs the guards
//! and the template, reads the result back and reports (exit 0 or 5). It writes no files.

use std::ffi::OsString;

use crate::model_plan::OpRequest;
use crate::protocol::{self, exit};

pub mod analyze;
pub mod decide;
pub mod execute;
#[cfg(windows)]
mod run_win;

pub use decide::{Prepared, decide, exit_for};
pub use execute::execute_local;

/// The command-line flag that makes this executable act as the helper.
pub const FLAG: &str = "--disk-op";

/// The name of the machine-wide mutex that lets one disk operation run at a time.
pub const MUTEX: &str = "Global\\SweepLoomDiskOp";

/// The argument after [`FLAG`], or `None` when the flag is absent.
#[must_use]
pub fn argument_of(args: &[OsString]) -> Option<String> {
    let at = args.iter().position(|arg| arg == FLAG)?;
    Some(
        args.get(at + 1)
            .and_then(|arg| arg.to_str())
            .unwrap_or_default()
            .to_owned(),
    )
}

/// Decode the request and check its format and age. `Err` is the exit code (2).
pub fn accept(argument: &str, now_ms: u64) -> Result<OpRequest, i32> {
    let request = protocol::decode_request(argument).map_err(|_| exit::MALFORMED)?;
    protocol::check_time(&request, now_ms).map_err(|_| exit::MALFORMED)?;
    Ok(request)
}

fn now_ms() -> u64 {
    std::time::SystemTime::now()
        .duration_since(std::time::UNIX_EPOCH)
        .map_or(0, |d| u64::try_from(d.as_millis()).unwrap_or(u64::MAX))
}

/// `None` when `args` has no `--disk-op` (the caller continues as the normal GUI), else
/// the exit code of the helper.
#[must_use]
pub fn run_from_args<I>(args: I) -> Option<i32>
where
    I: IntoIterator<Item = OsString>,
{
    let args: Vec<OsString> = args.into_iter().collect();
    let argument = argument_of(&args)?;
    Some(run(&argument))
}

/// The helper's re-check in this process: read the layout again (and, for Resize, the
/// exact bounds Windows reports), then [`decide()`]. The elevated VHDX test uses it so its
/// steps pass exactly the checks the helper runs.
#[cfg(windows)]
pub fn prepare_local(request: &OpRequest) -> Result<Prepared, crate::model_ops::Block> {
    run_win::recheck(request)
}

#[cfg(windows)]
fn run(argument: &str) -> i32 {
    if !crate::win::host::is_elevated() {
        return exit::MALFORMED;
    }
    match accept(argument, now_ms()) {
        Ok(request) => run_win::serve(&request),
        Err(code) => code,
    }
}

#[cfg(not(windows))]
fn run(argument: &str) -> i32 {
    let _ = accept(argument, now_ms());
    exit::MALFORMED
}

#[cfg(test)]
#[path = "tests.rs"]
mod tests;

#[cfg(test)]
#[path = "env_tests.rs"]
mod env_tests;
