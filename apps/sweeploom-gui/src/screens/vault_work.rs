//! Kept because `screens/mod.rs` (frozen at Vault P0) declares and re-exports from this path.
//! The Vault state lives in `vault_state.rs`; the old form-and-job module is gone.

pub use super::vault::state::VaultScreen;
pub(crate) use super::vault::state::{LockReason, UnreadableKind, VaultFake, VaultStatus};
