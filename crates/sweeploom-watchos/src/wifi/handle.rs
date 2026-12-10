//! The handle of a running listener.

use std::fmt;

/// A running listener. Dropping it stops the listener and frees every OS handle.
pub struct Handle {
    stop: Option<Box<dyn FnOnce() + Send>>,
}

impl Handle {
    /// A handle that runs `stop` once, when dropped.
    pub fn new(stop: impl FnOnce() + Send + 'static) -> Self {
        Self {
            stop: Some(Box::new(stop)),
        }
    }
}

impl fmt::Debug for Handle {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.write_str("Handle")
    }
}

impl Drop for Handle {
    fn drop(&mut self) {
        if let Some(stop) = self.stop.take() {
            stop();
        }
    }
}
