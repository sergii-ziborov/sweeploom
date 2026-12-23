//! Folder inspector inventory.

mod discover;
mod discover_limits;
mod discover_scan;
mod discover_volume;
mod facts;
mod node;
mod roots;
mod roots_system;
mod scan;
mod scan_facts;
mod scan_fold;
mod scan_meta;
mod scan_queue;
mod scan_shared;

pub use discover::{discover_projects, discover_projects_from, discover_projects_with};
pub use discover_limits::DiscoverLimits;
pub use facts::{
    LOCKFILE_NAMES, LockFact, ProjectFacts, ProjectScan, WalkedSubtree, is_lockfile_name,
};
pub use node::{DirectoryNode, InventoryLimits, InventoryReport, MAX_UNREAD_LISTED};
pub use roots::{developer_roots, is_discoverable_below, review_scan_roots};
pub use roots_system::{HostOs, is_virtual_fs, is_volume_root, is_walkable_mount};
pub use scan::{
    ScanTick, scan_inventory, scan_inventory_cancellable, scan_inventory_counting,
    scan_inventory_with,
};

#[cfg(test)]
mod discover_tests;
#[cfg(test)]
mod facts_tests;
#[cfg(test)]
mod parallel_tests;
#[cfg(test)]
mod scan_explorer_tests;
#[cfg(test)]
mod tests;
