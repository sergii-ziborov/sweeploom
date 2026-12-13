//! Titles of open windows and of browser tabs.
//!
//! Windows lists top-level window titles and reads the tab strip of a browser
//! window through UI Automation: no administrator rights, no page content, no
//! URLs, no cookies and no history. The tab strip is asked for tab names only.
//! Private windows are listed without their title and their tabs are not read.
//!
//! Linux and macOS return an honest "not available" state: Linux has no cheap
//! window-title source without an X11 client library, and macOS only gives
//! window titles to apps with the Screen Recording permission.

mod clean;
mod guard;
#[cfg(not(windows))]
mod other;
#[cfg(windows)]
mod uia;
#[cfg(windows)]
mod win;

#[cfg(not(windows))]
use other as sys;
#[cfg(windows)]
use win as sys;

use std::time::Duration;

pub use clean::{clean_tab_title, is_private_title};

/// One top-level window.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct OpenWindow {
    /// Process that owns the window.
    pub pid: u32,
    /// Window title. `Private window` for a private browsing window.
    pub title: String,
    /// A private browsing window: its tabs are not read.
    pub private: bool,
}

/// One tab of a browser window.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct OpenTab {
    /// Browser process that owns the window.
    pub pid: u32,
    /// Which browser window of this read the tab is in, counted from 0.
    pub window: usize,
    /// Tab title as the tab strip shows it.
    pub title: String,
    /// The tab that is showing in its window.
    pub active: bool,
}

/// What this platform can read.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct Support {
    /// Top-level window titles.
    pub windows: bool,
    /// Browser tab titles.
    pub tabs: bool,
    /// Why something is missing, for the interface.
    pub reason: &'static str,
}

/// What to read.
#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct Request {
    /// Processes whose windows to list.
    pub window_pids: Vec<u32>,
    /// Browser processes whose windows also get their tab strip read.
    pub tab_pids: Vec<u32>,
}

/// Result of one read.
#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct Titles {
    /// Visible top-level windows of the requested processes.
    pub windows: Vec<OpenWindow>,
    /// Tabs of the requested browser windows, in tab-strip order.
    pub tabs: Vec<OpenTab>,
    /// The tab read ran out of time; `tabs` holds what an earlier read found
    /// or nothing.
    pub timed_out: bool,
    /// Browser windows whose tab strip had no readable tabs.
    pub unreadable: usize,
}

/// What the current platform can read.
#[must_use]
pub fn support() -> Support {
    sys::support()
}

/// Read titles. Call it off the UI thread: it blocks for at most `budget`
/// plus the time the window list takes, which is a few milliseconds.
#[must_use]
pub fn read(request: &Request, budget: Duration) -> Titles {
    let mut windows = sys::windows(&request.window_pids);
    hide_private(&mut windows, &[]);
    let mut titles = Titles {
        windows,
        ..Titles::default()
    };
    if request.tab_pids.is_empty() || !support().tabs {
        return titles;
    }
    let targets = sys::tab_windows(&request.tab_pids);
    if targets.is_empty() {
        return titles;
    }
    let asked = targets.clone();
    match guard::run(budget, move || sys::tabs(&targets)) {
        Some(read) => {
            hide_private(&mut titles.windows, &read.private);
            titles.tabs = read.tabs;
            titles.unreadable = read.unreadable;
        }
        None => {
            // Whether these windows are private is not known: show no title.
            titles.windows.retain(|window| {
                !asked
                    .iter()
                    .any(|target| target.pid == window.pid && target.title == window.title)
            });
            titles.timed_out = true;
        }
    }
    titles
}

/// Mark private windows and drop their titles. A window is private when its
/// title says so, or when the browser reported its accessible title as
/// private (`(pid, title)` in `reported`: Chromium puts "Incognito" only in
/// the accessible title, not in the window text).
fn hide_private(windows: &mut [OpenWindow], reported: &[(u32, String)]) {
    for window in windows {
        let known = reported
            .iter()
            .any(|(pid, title)| *pid == window.pid && *title == window.title);
        if known || is_private_title(&window.title) {
            window.private = true;
            window.title = "Private window".to_owned();
        }
    }
}

/// Tabs of the windows read, and how many windows gave none.
#[derive(Debug, Default)]
pub(crate) struct TabRead {
    pub tabs: Vec<OpenTab>,
    pub unreadable: usize,
    /// `(pid, window title)` of windows whose accessible title is private.
    pub private: Vec<(u32, String)>,
}

/// A browser window to read: its process, handle and window title.
#[derive(Clone, Debug)]
#[cfg_attr(not(windows), allow(dead_code))]
pub(crate) struct Target {
    pub pid: u32,
    pub hwnd: isize,
    pub title: String,
}

#[cfg(test)]
mod tests;
