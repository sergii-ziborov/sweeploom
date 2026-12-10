//! Registry reads: optimize history, OS TRIM, page files. Owner: D1.
//!
//! **Stub.**

use crate::model_more::OptimizeStats;
use crate::model_volume::VolumeId;

/// `HKLM\SOFTWARE\Microsoft\Dfrg\Statistics\Volume{guid}` for `volume`.
#[must_use]
pub fn optimize_stats(_volume: &VolumeId) -> Option<OptimizeStats> {
    None
}

/// `DisableDeleteNotification == 0`.
#[must_use]
pub fn trim_enabled_os() -> Option<bool> {
    None
}
