//! Windows: WLAN notifications and the WLAN-AutoConfig event log (W2). **Stub.**

use std::io;

use super::{Handle, Options, Sink, unsupported};

pub(super) fn start(opts: Options, sink: Sink) -> io::Result<Handle> {
    let _ = (opts, sink);
    Err(unsupported())
}
