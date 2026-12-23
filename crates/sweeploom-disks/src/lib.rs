//! Disks, partitions, space, physical layout, health and safe operations.
//!
//! Reads never need admin rights where the OS allows it. Writes run in a separate
//! elevated helper after the OS asks for permission and after three independent
//! safety checks (GUI, helper, PowerShell prologue). This crate holds the data model,
//! the pure helpers, the fake machine used by tests and shots, and the platform backends.
//!
//! **Contract status (Disks P0):** the model, `kinds`, `clusters` and `fake*` are final.
//! The platform backends, `safety`, `plan`, `fingerprint`, `protocol`, `ease`, `sample` and
//! the helper are stubs with final signatures; packages D1, D2 and D3 fill them in.

use std::fmt;
use std::sync::atomic::AtomicBool;

use crossbeam_channel::{Receiver, Sender};

pub mod activity;
pub mod clone;
pub mod clusters;
pub mod ease;
pub mod ease_rules;
pub mod fake;
pub mod fake_build;
pub mod fake_data;
pub mod fake_health;
pub mod fake_map;
pub mod fake_ops;
pub mod fake_tree;
pub mod fingerprint;
pub mod helper;
pub mod kinds;
pub mod linux;
pub mod macos;
pub mod model;
pub mod model_more;
pub mod model_ops;
pub mod model_plan;
pub mod model_volume;
pub mod plan;
pub mod protocol;
pub mod safety;
pub mod safety_rules;
pub mod sample;
pub mod win;

pub use model::{
    Bus, Disk, DiskId, DiskSnapshot, Extent, ForeignFs, Managed, Media, PartKind, Partition,
    TableStyle,
};
pub use model_more::{
    Analysis, ClusterMap, Counters, DiskHealth, HealthStatus, KeepWhy, NvmeHealth, OptimizeStats,
    Placement, Run, SampleInput, SpaceClass, Verdict, VerdictSource,
};
pub use model_ops::{
    Allow, Block, Check, FsChoice, OpClass, OpKind, OptimizeMode, RepairMode, Rule, Spot, Target,
};
pub use model_plan::{BarPart, OpEvent, OpRequest, Phase, Plan};
pub use model_volume::{
    Battery, BitLocker, FsKind, HostFacts, Platform, VolFlags, Volume, VolumeId,
};

/// Why a read or an operation failed.
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum DiskError {
    /// Windows refused. `admin_helps` says whether running the Analyze helper would change that.
    Denied {
        /// An elevated read could succeed.
        admin_helps: bool,
    },
    /// The disk or volume is gone.
    NotFound,
    /// Not available on this platform or in this build.
    Unsupported(&'static str),
    /// An OS call failed.
    Io(String),
    /// OS output could not be understood.
    Parse(String),
    /// The OS took too long.
    Timeout,
    /// The caller asked to stop.
    Cancelled,
    /// The elevated helper failed.
    Helper {
        /// Process exit code.
        code: i32,
        /// What the helper said.
        text: String,
    },
}

impl fmt::Display for DiskError {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        match self {
            Self::Denied { admin_helps: true } => {
                f.write_str("Access denied. Analyze as admin can read this.")
            }
            Self::Denied { admin_helps: false } => f.write_str("Access denied."),
            Self::NotFound => f.write_str("The disk is gone."),
            Self::Unsupported(what) => write!(f, "Not available here: {what}"),
            Self::Io(text) | Self::Parse(text) => f.write_str(text),
            Self::Timeout => f.write_str("Windows took too long to answer."),
            Self::Cancelled => f.write_str("Cancelled."),
            Self::Helper { code, text } => write!(f, "The helper stopped ({code}): {text}"),
        }
    }
}

impl std::error::Error for DiskError {}

/// Read side. No method needs admin; methods that need it return `Denied { admin_helps: true }`.
pub trait DiskBackend: Send + Sync {
    /// Every disk, partition and volume.
    fn snapshot(&self) -> Result<DiskSnapshot, DiskError>;
    /// Health of one disk.
    fn health(&self, disk: &DiskId) -> Result<DiskHealth, DiskError>;
    /// Place files; `progress(done, total)` is called at most every 100 ms; `stop` is polled per file.
    fn place(
        &self,
        input: &SampleInput,
        stop: &AtomicBool,
        progress: &mut dyn FnMut(u32, u32),
    ) -> Result<ClusterMap, DiskError>;
    /// Bitmap in-process: `Ok` only when this process is elevated.
    fn bitmap(&self, volume: &VolumeId) -> Result<ClusterMap, DiskError>;
}

/// Write side. One operation at a time.
pub trait OpRunner: Send + Sync {
    /// Start `request`. Events arrive on the handle.
    fn start(&self, request: OpRequest) -> Result<OpHandle, DiskError>;
}

/// A running operation.
pub struct OpHandle {
    /// Events from the helper, ending with `Done` or `Lost`.
    pub events: Receiver<OpEvent>,
    /// Send `()` to ask the operation to stop.
    pub cancel: Sender<()>,
}

/// The backend for `platform`: the real one where this build can run it, else the fake machine.
#[must_use]
pub fn backend(platform: Platform) -> Box<dyn DiskBackend> {
    match platform {
        Platform::Windows if cfg!(windows) => Box::new(win::backend::WinBackend),
        Platform::Linux if cfg!(target_os = "linux") => Box::new(linux::LinuxBackend),
        Platform::MacFull | Platform::MacStore if cfg!(target_os = "macos") => {
            Box::new(macos::MacBackend {
                store: platform == Platform::MacStore,
            })
        }
        _ => Box::new(fake::FakeBackend::new()),
    }
}

/// The operation runner: the elevated-helper runner on Windows, else one that refuses.
#[must_use]
pub fn runner() -> Box<dyn OpRunner> {
    if cfg!(windows) {
        Box::new(win::runner::WinRunner)
    } else {
        Box::new(UnsupportedRunner)
    }
}

/// Runner for platforms where SweepLoom changes no disks.
struct UnsupportedRunner;

impl OpRunner for UnsupportedRunner {
    fn start(&self, _request: OpRequest) -> Result<OpHandle, DiskError> {
        Err(DiskError::Unsupported("disk changes are Windows only"))
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn every_model_type_round_trips_through_json() {
        let (backend, _) = fake::pair();
        let snapshot = backend.snapshot().unwrap();
        let text = serde_json::to_string(&snapshot).unwrap();
        assert_eq!(
            serde_json::from_str::<DiskSnapshot>(&text).unwrap(),
            snapshot
        );
        let health = backend.health(&snapshot.disks[0].id).unwrap();
        let text = serde_json::to_string(&health).unwrap();
        assert_eq!(serde_json::from_str::<DiskHealth>(&text).unwrap(), health);
    }

    #[test]
    fn u128_counters_survive_json_beyond_u64() {
        let (backend, _) = fake::pair();
        let snapshot = backend.snapshot().unwrap();
        let mut health = backend.health(&snapshot.disks[0].id).unwrap();
        let nvme = health.nvme.as_mut().unwrap();
        nvme.data_written_units = u128::from(u64::MAX) * 3;
        let text = serde_json::to_string(&health).unwrap();
        assert_eq!(serde_json::from_str::<DiskHealth>(&text).unwrap(), health);
    }

    #[test]
    fn a_fallback_backend_exists_for_every_platform() {
        for platform in [
            Platform::Windows,
            Platform::Linux,
            Platform::MacFull,
            Platform::MacStore,
        ] {
            let _ = backend(platform);
        }
    }

    #[test]
    fn the_runner_refuses_off_windows_and_stubs_say_so_on_it() {
        let request = OpRequest {
            v: 1,
            id: String::new(),
            op: OpKind::Check,
            target: Target {
                disk: DiskId {
                    number: 0,
                    unique: String::new(),
                },
                extent: Extent::new(0, 0),
                volume: None,
            },
            fingerprint: String::new(),
            token: String::new(),
            issued_ms: 0,
            pipe: String::new(),
            client_sid: String::new(),
            client_pid: 0,
        };
        assert!(matches!(
            runner().start(request),
            Err(DiskError::Unsupported(_))
        ));
    }
}
