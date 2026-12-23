//! Visible browser window titles used by the process table.
//!
//! Only main browser processes own window titles. The reader deliberately does
//! not inspect tab strips or attribute a window title to a renderer process.

use sweeploom_core::{BrowserPart, ProcessSnapshot, browser_identity};
use sweeploom_tabs::Request;

pub(super) fn title_request(processes: &[ProcessSnapshot]) -> Request {
    let mut request = Request::default();
    for process in processes {
        if browser_identity(process).is_some_and(|identity| identity.part == BrowserPart::Main) {
            request.window_pids.push(process.pid);
        }
    }
    request.window_pids.sort_unstable();
    request
}
