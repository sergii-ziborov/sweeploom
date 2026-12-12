//! Test helpers: a process-wide lock around the app-data override, so tests that point the vault at
//! a temporary directory never see each other's files (I.2: no test reads the real app data).

use std::path::Path;
use std::sync::{Mutex, MutexGuard, PoisonError};

use sweeploom_vault::set_app_data_override;

static LOCK: Mutex<()> = Mutex::new(());

/// Holds the lock and the override; both go when it drops.
pub(crate) struct AppData {
    _lock: MutexGuard<'static, ()>,
}

impl Drop for AppData {
    fn drop(&mut self) {
        set_app_data_override(None);
    }
}

/// Point the vault's app data at `dir` until the guard drops.
pub(crate) fn app_data(dir: &Path) -> AppData {
    let lock = LOCK.lock().unwrap_or_else(PoisonError::into_inner);
    let _ = std::fs::create_dir_all(dir);
    set_app_data_override(Some(dir.to_path_buf()));
    AppData { _lock: lock }
}
