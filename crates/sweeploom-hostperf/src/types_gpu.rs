//! GPU readings: engine utilization and memory per adapter and per process. Frozen (M0); extended
//! in M1 (adapter kind, driver, issues, per-adapter processes, NPU). Every M1 field is defaulted and
//! nothing was renamed. One meaning changed on purpose: `GpuNow::total_pct`, `engines`, `adapters`
//! and `per_pid` now leave the NPU out; it has its own field.

/// Load of one engine type, such as "3D", "VideoDecode" or "Copy".
#[derive(Clone, Debug, Default, PartialEq)]
pub struct GpuEngine {
    /// Engine type.
    pub kind: String,
    /// Utilization, percent.
    pub pct: f32,
}

/// What sort of device an adapter is.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub enum AdapterKind {
    /// Not told apart (no bits, no sizes).
    #[default]
    Unknown,
    /// Graphics on the processor, using system memory.
    Integrated,
    /// A graphics card with its own memory.
    Discrete,
    /// A software renderer, such as the Microsoft Basic Render Driver.
    Software,
    /// A neural processing unit (compute only).
    Npu,
}

/// Driver facts of a device.
#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct DriverInfo {
    /// Version, such as `32.0.101.8991`.
    pub version: Option<String>,
    /// Date as (year, month, day).
    pub date: Option<(u16, u8, u8)>,
    /// Provider, such as "Intel Corporation".
    pub provider: Option<String>,
}

/// Something wrong with an adapter, or worth a look.
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum GpuIssue {
    /// Device Manager reports a problem code (43 is "stopped by Windows").
    Problem {
        /// `CM_PROB_*` code.
        code: u32,
    },
    /// No real adapter works; only the Microsoft Basic Render Driver is left.
    BasicRenderOnly,
    /// Driver resets (Display event 4101) in the last 30 days.
    Resets {
        /// How many.
        count: u32,
        /// When the last one happened, unix seconds; 0 when unknown.
        last_unix: u64,
    },
    /// The adapter's own memory pool is 90 % full or more.
    MemoryNearlyFull {
        /// In use, bytes.
        used: u64,
        /// Pool size, bytes.
        total: u64,
    },
    /// The driver is more than two years old.
    OldDriver {
        /// Age in days.
        age_days: u32,
    },
}

/// Which pool an adapter's memory comes from.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub enum MemPool {
    /// Memory on the card.
    #[default]
    Dedicated,
    /// System memory the adapter may use.
    Shared,
}

/// The memory that matters for one adapter.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub struct MemUse {
    /// In use, bytes.
    pub used: Option<u64>,
    /// Pool size, bytes.
    pub total: Option<u64>,
    /// The pool.
    pub pool: MemPool,
    /// Memory set aside for the adapter at boot (an iGPU's dedicated slice), bytes.
    pub reserved: Option<u64>,
}

/// One graphics adapter (or the NPU).
#[derive(Clone, Debug, Default, PartialEq)]
pub struct GpuAdapter {
    /// Locally unique id, `0x00000000_0x0000C3F2`. Empty for a device that is not running.
    pub luid: String,
    /// Marketing name, when known.
    pub name: Option<String>,
    /// Dedicated memory in use, bytes.
    pub dedicated_used: Option<u64>,
    /// Dedicated memory in all, bytes.
    pub dedicated_total: Option<u64>,
    /// Shared (system) memory in use, bytes.
    pub shared_used: Option<u64>,
    /// Shared memory the adapter may use, bytes.
    pub shared_total: Option<u64>,
    /// Busiest engine type, percent.
    pub total_pct: f32,
    /// Engine types with any load.
    pub engines: Vec<GpuEngine>,
    /// What sort of device it is.
    pub kind: AdapterKind,
    /// Driver version, date and provider.
    pub driver: DriverInfo,
    /// Problems found; the order is not promised.
    pub issues: Vec<GpuIssue>,
    /// Processes on this adapter: busiest first, then by memory, at most 64.
    pub procs: Vec<GpuProc>,
    /// Plug and Play instance id, when matched.
    pub pnp_id: Option<String>,
}

/// One process's use of the GPU.
#[derive(Clone, Debug, Default, PartialEq)]
pub struct GpuProc {
    /// Process id.
    pub pid: u32,
    /// Busiest engine type (the maximum over types of the per-type sum), percent.
    pub total_pct: f32,
    /// Per engine type.
    pub engines: Vec<GpuEngine>,
    /// Dedicated memory, bytes.
    pub dedicated: Option<u64>,
    /// Shared memory, bytes.
    pub shared: Option<u64>,
    /// Committed memory, bytes.
    pub committed: Option<u64>,
}

/// One GPU reading.
#[derive(Clone, Debug, Default, PartialEq)]
pub struct GpuNow {
    /// Busiest engine type over all graphics adapters (the NPU is not counted), percent.
    pub total_pct: f32,
    /// Per engine type over all graphics adapters (no "Neural").
    pub engines: Vec<GpuEngine>,
    /// Graphics adapters in LUID order (the NPU is not among them).
    pub adapters: Vec<GpuAdapter>,
    /// Processes that use the graphics adapters, busiest first (NPU-only processes are not here).
    pub per_pid: Vec<GpuProc>,
    /// The neural processing unit, when there is one; its `kind` is [`AdapterKind::Npu`].
    pub npu: Option<GpuAdapter>,
    /// Present display or accelerator devices that have a problem and no running adapter. Their
    /// `luid` is empty and their `issues` are not.
    pub offline: Vec<GpuAdapter>,
}
