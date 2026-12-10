//! `WinRunner`: starts the elevated helper and relays its events. Owner: D2.
//!
//! **Stub.** `start` refuses.

use crate::model_plan::OpRequest;
use crate::{DiskError, OpHandle, OpRunner};

/// Runs operations through the elevated helper.
pub struct WinRunner;

impl OpRunner for WinRunner {
    fn start(&self, _request: OpRequest) -> Result<OpHandle, DiskError> {
        Err(DiskError::Unsupported("stub"))
    }
}
