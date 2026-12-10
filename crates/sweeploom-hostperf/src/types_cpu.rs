//! CPU readings: load split, clock, scheduler counters, topology and caches. Frozen (M0).

/// Why the clock is below what the CPU could do.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Throttle {
    /// At or above the base clock, nothing limits it.
    None,
    /// The limit is below the maximum: heat, power or the power plan.
    Limited,
    /// Below the base clock while busy: thermal or power throttling.
    Throttled,
}

/// One logical processor.
#[derive(Clone, Debug, Default, PartialEq)]
pub struct CoreExtra {
    /// Index in the OS order.
    pub index: usize,
    /// Current clock in MHz.
    pub clock_mhz: Option<u32>,
    /// Performance relative to the base clock, percent (100 = base, above 100 = boost).
    pub perf_pct: Option<f32>,
    /// Parked by the power manager.
    pub parked: Option<bool>,
}

/// What one CPU reading adds to the process table's numbers. Every field is `None` when the OS
/// does not say.
#[derive(Clone, Debug, Default, PartialEq)]
pub struct CpuExtra {
    /// Whole-machine load, 0 to 100.
    pub total_pct: Option<f32>,
    /// User-mode share of the whole machine, percent.
    pub user_pct: Option<f32>,
    /// Kernel share without interrupts and DPCs, percent.
    pub kernel_pct: Option<f32>,
    /// Interrupt handling, percent.
    pub interrupt_pct: Option<f32>,
    /// Deferred procedure calls, percent.
    pub dpc_pct: Option<f32>,
    /// Effective clock now, MHz.
    pub clock_mhz: Option<u32>,
    /// Base clock, MHz.
    pub base_mhz: Option<u32>,
    /// Highest clock the CPU may reach, MHz.
    pub max_mhz: Option<u32>,
    /// The OS limit on the clock right now, MHz.
    pub limit_mhz: Option<u32>,
    /// Performance relative to the base clock, percent.
    pub perf_pct: Option<f32>,
    /// Whether the clock is held down.
    pub throttle: Option<Throttle>,
    /// CPU temperature in Celsius (Linux only).
    pub temp_c: Option<f32>,
    /// Threads waiting for a processor.
    pub queue_len: Option<u32>,
    /// Context switches per second.
    pub ctx_switches_ps: Option<f64>,
    /// Hardware interrupts per second.
    pub interrupts_ps: Option<f64>,
    /// System calls per second.
    pub syscalls_ps: Option<f64>,
    /// Processes running.
    pub processes: Option<u32>,
    /// Threads running.
    pub threads: Option<u32>,
    /// Open handles (Windows).
    pub handles: Option<u32>,
    /// Seconds since boot.
    pub uptime_s: Option<u64>,
    /// Active power plan, such as "Balanced".
    pub power_plan: Option<String>,
    /// Per logical processor details, when asked for.
    pub cores: Vec<CoreExtra>,
}

impl CpuExtra {
    /// Logical processors the power manager has parked.
    #[must_use]
    pub fn parked(&self) -> usize {
        self.cores
            .iter()
            .filter(|core| core.parked == Some(true))
            .count()
    }
}

/// Kind of a cache.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum CacheKind {
    /// Holds data and instructions.
    Unified,
    /// Instructions only.
    Instruction,
    /// Data only.
    Data,
}

/// One kind of cache and how many of it the machine has.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct CacheInfo {
    /// Level: 1, 2 or 3.
    pub level: u8,
    /// What it holds.
    pub kind: CacheKind,
    /// Size of one instance in KiB.
    pub size_kib: u32,
    /// How many instances.
    pub count: u32,
    /// Associativity.
    pub ways: Option<u8>,
    /// Line size in bytes.
    pub line_bytes: Option<u16>,
}

/// What does not change while the program runs.
#[derive(Clone, Debug, Default, PartialEq)]
pub struct CpuStatic {
    /// Marketing name.
    pub model: String,
    /// Vendor string, such as "GenuineIntel".
    pub vendor: Option<String>,
    /// Instruction set: "x86_64", "aarch64".
    pub arch: String,
    /// Sockets.
    pub packages: u32,
    /// Physical cores.
    pub physical_cores: u32,
    /// Logical processors.
    pub logical_cores: u32,
    /// Performance cores (hybrid CPUs).
    pub performance_cores: Option<u32>,
    /// Efficiency cores (hybrid CPUs).
    pub efficiency_cores: Option<u32>,
    /// NUMA nodes.
    pub numa_nodes: Option<u32>,
    /// Every cache level.
    pub caches: Vec<CacheInfo>,
}

impl CpuStatic {
    /// Total KiB of a cache level across all instances and kinds.
    #[must_use]
    pub fn cache_total_kib(&self, level: u8) -> u64 {
        self.caches
            .iter()
            .filter(|cache| cache.level == level)
            .map(|cache| u64::from(cache.size_kib) * u64::from(cache.count))
            .sum()
    }
}
