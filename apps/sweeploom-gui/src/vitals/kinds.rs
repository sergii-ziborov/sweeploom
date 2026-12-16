//! The kinds of metric modal, their tabs and what a modal opens on (frozen, Add-on M0).

use std::path::PathBuf;

use sweeploom_core::{ProcessKey, SessionId};

/// What a modal is about.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash)]
pub(crate) enum Vital {
    /// Processor.
    Cpu,
    /// Memory.
    Memory,
    /// Disks and space.
    Disk,
    /// Network interfaces.
    Network,
    /// Graphics adapters.
    Gpu,
    /// Sessions that look idle.
    Idle,
}

/// A tab inside a metric modal.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash)]
pub(crate) enum Tab {
    /// The headline numbers and the history chart.
    Overview,
    /// CPU: a core by time heatmap.
    Cores,
    /// CPU: load split, clock and throttling, scheduler counters, topology and caches.
    Details,
    /// Memory: every part of memory, commit, pools, page files and faults.
    Composition,
    /// Memory: slots, module sizes and speed.
    Hardware,
    /// Network: one card per adapter with addresses, gateway, DNS and Wi-Fi.
    Adapters,
    /// GPU: load per engine type and adapter.
    Engines,
    /// A table of processes (or sessions).
    Apps,
    /// Disk: volumes with free space.
    Volumes,
    /// Disk: throughput and busy time.
    Activity,
    /// Disk: the largest measured folders.
    Locations,
    /// Disk: Cleanup candidates.
    Reclaim,
    /// GPU: the neural processing unit (M1; only offered when the machine has one).
    Npu,
}

impl Tab {
    /// Label in the tab bar.
    pub(crate) const fn label(self) -> &'static str {
        match self {
            Self::Overview => "Overview",
            Self::Cores => "Cores",
            Self::Details => "Details",
            Self::Composition => "Composition",
            Self::Hardware => "Hardware",
            Self::Adapters => "Adapters",
            Self::Engines => "Engines",
            Self::Apps => "Apps",
            Self::Volumes => "Volumes",
            Self::Activity => "Activity",
            Self::Locations => "Locations",
            Self::Reclaim => "Reclaim",
            Self::Npu => "NPU",
        }
    }
}

impl Vital {
    /// Every modal, in tile order.
    pub(crate) const ALL: [Self; 6] = [
        Self::Memory,
        Self::Cpu,
        Self::Disk,
        Self::Network,
        Self::Idle,
        Self::Gpu,
    ];

    /// Title of the modal.
    pub(crate) const fn title(self) -> &'static str {
        match self {
            Self::Cpu => "CPU",
            Self::Memory => "Memory",
            Self::Disk => "Disk",
            Self::Network => "Network",
            Self::Gpu => "GPU",
            Self::Idle => "Idle sessions",
        }
    }

    /// The tabs of this modal, first one opens by default. Idle sessions has none.
    pub(crate) const fn tabs(self) -> &'static [Tab] {
        match self {
            Self::Cpu => &[Tab::Overview, Tab::Cores, Tab::Details, Tab::Apps],
            Self::Memory => &[Tab::Overview, Tab::Composition, Tab::Apps, Tab::Hardware],
            Self::Disk => &[Tab::Volumes, Tab::Activity, Tab::Locations, Tab::Reclaim],
            Self::Network => &[Tab::Overview, Tab::Adapters, Tab::Apps],
            Self::Gpu => &[Tab::Overview, Tab::Engines, Tab::Apps],
            Self::Idle => &[],
        }
    }

    /// The tabs when the machine does or does not have an NPU (M1 addition): the GPU modal gets a
    /// fourth tab; every other modal is as `tabs()`.
    pub(crate) const fn tabs_on(self, npu: bool) -> &'static [Tab] {
        match (self, npu) {
            (Self::Gpu, true) => &[Tab::Overview, Tab::Engines, Tab::Apps, Tab::Npu],
            _ => self.tabs(),
        }
    }

    /// The tab that opens first.
    pub(crate) const fn first_tab(self) -> Tab {
        match self.tabs() {
            [first, ..] => *first,
            [] => Tab::Overview,
        }
    }
}

/// What the modal should highlight when it opens.
#[derive(Clone, Debug, PartialEq, Eq)]
pub(crate) enum Focus {
    /// Nothing.
    None,
    /// A logical core.
    Core(usize),
    /// A session row.
    Session(SessionId),
    /// A process row.
    Process(ProcessKey),
    /// A folder (Disk › Locations).
    Path(PathBuf),
}

/// History range of a chart.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash, Default)]
pub(crate) enum Range {
    /// The last 10 minutes at the sampling cadence.
    #[default]
    Recent,
    /// The last 24 hours, per minute.
    Day,
    /// The last 7 days, per hour.
    Week,
}
