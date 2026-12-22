//! Exact process identities for files that actually failed with a locking error.
use std::path::PathBuf;
use sweeploom_core::ProcessKey;

/// One process proved by the OS to hold a failed path.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct ProcessLock {
    /// PID plus start time, safe to revalidate before signalling.
    pub key: ProcessKey,
    /// Application name reported by the OS.
    pub name: String,
}

/// Resolve lockers only after a real sharing/lock failure.
#[cfg(windows)]
pub fn locking_processes(paths: &[PathBuf]) -> Result<Vec<ProcessLock>, String> {
    crate::lockers_windows::locking_processes(paths)
}

/// No heuristic process matching on platforms without an exact locker adapter.
#[cfg(not(windows))]
pub fn locking_processes(_paths: &[PathBuf]) -> Result<Vec<ProcessLock>, String> {
    Err("Unsupported: exact locker discovery is available only on Windows.".into())
}
