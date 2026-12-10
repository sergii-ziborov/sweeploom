//! OS listeners for Watch: Wi-Fi link events, removable-drive facts and code signatures.
//!
//! Frozen contract (Watch 2, W2-0). Every function here only reads: the crate never changes a
//! network, a drive or a file. Package W2 fills in the platform backends behind the signatures;
//! the P0 stubs return `Unsupported`.

pub mod drive;
pub mod sign;
pub mod wifi;

#[cfg(test)]
#[path = "tests_grep.rs"]
mod grep;
#[cfg(test)]
#[path = "tests_smoke.rs"]
mod smoke;
