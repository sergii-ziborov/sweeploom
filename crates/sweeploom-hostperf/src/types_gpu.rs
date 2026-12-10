//! GPU readings: engine utilization and memory per adapter and per process. Frozen (M0).

/// Load of one engine type, such as "3D", "VideoDecode" or "Copy".
#[derive(Clone, Debug, Default, PartialEq)]
pub struct GpuEngine {
    /// Engine type.
    pub kind: String,
    /// Utilization, percent.
    pub pct: f32,
}

/// One graphics adapter.
#[derive(Clone, Debug, Default, PartialEq)]
pub struct GpuAdapter {
    /// Locally unique id, `0x00000000_0x0000C3F2`.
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
    /// Busiest engine type over all adapters, percent.
    pub total_pct: f32,
    /// Per engine type over all adapters.
    pub engines: Vec<GpuEngine>,
    /// Adapters in LUID order.
    pub adapters: Vec<GpuAdapter>,
    /// Processes that use the GPU, busiest first.
    pub per_pid: Vec<GpuProc>,
}
