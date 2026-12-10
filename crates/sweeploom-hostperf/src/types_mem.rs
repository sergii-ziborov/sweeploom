//! Memory readings: composition, commit, pools, page files, faults, RAM hardware and per-process
//! private memory. Frozen (M0).

use crate::Pressure;

/// One page file or swap file.
#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct PageFile {
    /// Path, such as `C:\pagefile.sys`.
    pub path: String,
    /// Allocated size in bytes.
    pub size: u64,
    /// Bytes in use.
    pub used: u64,
    /// Peak bytes in use.
    pub peak: u64,
}

/// What one memory reading gives. Windows fills the Windows fields, macOS the macOS ones, Linux
/// `cached`, swap and commit.
#[derive(Clone, Debug, Default, PartialEq)]
pub struct MemParts {
    /// Installed and usable bytes.
    pub total: u64,
    /// Bytes a program can use now without waiting.
    pub available: u64,
    /// Windows: in use (total - modified - standby - free).
    pub in_use: Option<u64>,
    /// Windows: modified pages not yet written.
    pub modified: Option<u64>,
    /// Windows: standby (cached) pages, all priorities.
    pub standby: Option<u64>,
    /// Windows: standby at normal priority.
    pub standby_normal: Option<u64>,
    /// Windows: standby at core priority.
    pub standby_core: Option<u64>,
    /// Windows: standby at reserve priority.
    pub standby_reserve: Option<u64>,
    /// Windows: free and zeroed pages.
    pub free: Option<u64>,
    /// Windows: zeroed pages ready for use (part of `free`).
    pub zeroed: Option<u64>,
    /// Windows: compressed store (the Memory Compression process); macOS: compressor.
    pub compressed: Option<u64>,
    /// Windows: reserved by hardware and firmware.
    pub hardware_reserved: Option<u64>,
    /// macOS: wired.
    pub wired: Option<u64>,
    /// macOS: app memory.
    pub app: Option<u64>,
    /// Windows: system cache; macOS and Linux: cached files.
    pub cached: Option<u64>,
    /// Committed bytes.
    pub commit_used: Option<u64>,
    /// Commit limit in bytes.
    pub commit_limit: Option<u64>,
    /// Highest commit so far.
    pub commit_peak: Option<u64>,
    /// Windows: paged kernel pool.
    pub paged_pool: Option<u64>,
    /// Windows: non-paged kernel pool.
    pub nonpaged_pool: Option<u64>,
    /// Every page file (Windows) or swap file.
    pub page_files: Vec<PageFile>,
    /// Swap or page file bytes in use.
    pub swap_used: Option<u64>,
    /// Swap or page file size.
    pub swap_total: Option<u64>,
    /// Hard faults per second (Windows pages input, macOS pageins, Linux major faults).
    pub faults_ps: Option<f32>,
    /// All page faults per second.
    pub page_faults_ps: Option<f32>,
    /// Pages written to disk per second.
    pub pages_out_ps: Option<f32>,
    /// How tight memory is.
    pub pressure: Pressure,
    /// The rule that set the pressure, in a sentence.
    pub pressure_why: String,
}

impl MemParts {
    /// Bytes used by programs: `total - available`.
    #[must_use]
    pub fn used(&self) -> u64 {
        self.total.saturating_sub(self.available)
    }
}

/// One installed memory module.
#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct RamModule {
    /// Slot label such as "DIMM A1".
    pub locator: String,
    /// Size in bytes.
    pub size: u64,
    /// Rated speed in MT/s.
    pub speed_mts: Option<u32>,
    /// Speed it runs at in MT/s.
    pub configured_mts: Option<u32>,
    /// Maker.
    pub manufacturer: Option<String>,
    /// Part number.
    pub part: Option<String>,
}

/// The RAM hardware, where the firmware table can be read without admin rights.
#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct RamInfo {
    /// Physically installed bytes (can exceed what Windows reports as usable).
    pub installed: Option<u64>,
    /// Memory slots on the board.
    pub slots_total: Option<u32>,
    /// Slots with a module.
    pub slots_used: Option<u32>,
    /// Type such as "DDR5" or "LPDDR5".
    pub kind: Option<String>,
    /// Form factor such as "SODIMM" or "Row of chips".
    pub form: Option<String>,
    /// Error-correcting memory.
    pub ecc: Option<bool>,
    /// Modules.
    pub modules: Vec<RamModule>,
}

impl RamInfo {
    /// Highest rated speed among the modules, MT/s.
    #[must_use]
    pub fn speed_mts(&self) -> Option<u32> {
        self.modules
            .iter()
            .filter_map(|module| module.speed_mts)
            .max()
    }

    /// Highest configured speed among the modules, MT/s.
    #[must_use]
    pub fn configured_mts(&self) -> Option<u32> {
        self.modules
            .iter()
            .filter_map(|module| module.configured_mts)
            .max()
    }
}

/// One process's memory, from `GetProcessMemoryInfo` (Windows, processes of the same user).
#[derive(Clone, Debug, Default, PartialEq)]
pub struct ProcMem {
    /// Process id.
    pub pid: u32,
    /// Private bytes.
    pub private_bytes: Option<u64>,
    /// Working set in bytes.
    pub working_set: u64,
    /// Peak working set.
    pub peak_working_set: Option<u64>,
    /// Committed bytes (page file usage).
    pub commit: Option<u64>,
    /// Page faults since the process started.
    pub page_faults: Option<u64>,
    /// Private bytes gained per second since the previous reading. Negative when it shrank.
    pub growth_bps: Option<f64>,
}
