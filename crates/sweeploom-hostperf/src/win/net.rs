//! Interfaces: counters (`GetIfTable2`) and details (`GetAdaptersAddresses`, WLAN API). Owner: O. Stub.

use crate::{IfDetail, IfTotals};

/// Cumulative bytes of every hardware interface.
#[must_use]
pub fn totals() -> Vec<IfTotals> {
    Vec::new()
}

/// Addresses, gateways, DNS, link speed and the Wi-Fi association of every adapter.
#[must_use]
pub fn detail() -> Vec<IfDetail> {
    Vec::new()
}
