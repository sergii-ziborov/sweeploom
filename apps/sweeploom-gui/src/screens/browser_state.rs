//! Browser screen pane state.

use std::collections::HashSet;
use std::time::Instant;

use sweeploom_browser::StoredCompanion;
use sweeploom_core::{ProcessKey, SessionId};

use crate::sort::Sort;

/// Sub-view on the Browser screen.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash)]
pub enum BrowserPane {
    /// OS process trees.
    Trees,
    /// Open pages and browser processes.
    Tabs,
    /// Saved URLs.
    Later,
}

/// What the Tabs pane shows.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub enum BrowserTabsView {
    /// Actual open pages, not operating-system processes.
    #[default]
    OpenTabs,
    /// Browser and helper processes.
    Processes,
}

/// Selection and sort for Browser.
pub struct BrowserUi {
    /// Visible pane.
    pub pane: BrowserPane,
    /// Process table sort.
    pub tree_sort: Sort,
    /// Tab table sort.
    pub tab_sort: Sort,
    /// Stoppable trees checked for helper stop.
    pub tree_ids: HashSet<SessionId>,
    /// Row opened for member details.
    pub selected_tree: Option<SessionId>,
    /// Process opened on the Tabs pane.
    pub selected_tab: Option<ProcessKey>,
    /// Open pages or process details on the Tabs pane.
    pub tab_view: BrowserTabsView,
    /// Live desktop titles, independent of the Inspector's reader.
    pub titles: crate::open_titles::OpenTitles,
    /// Last companion read and its cache timestamp.
    pub companion: Option<StoredCompanion>,
    pub companion_at: Option<Instant>,
    pub companion_error: Option<String>,
    /// Later URLs checked for reopen/remove.
    pub later_urls: HashSet<String>,
    /// Confirm stop helpers.
    pub confirm_helpers: bool,
    /// Entries on the Later shelf, as last read.
    pub later_count: usize,
}

impl Default for BrowserUi {
    fn default() -> Self {
        Self {
            pane: BrowserPane::Trees,
            tree_sort: Sort::size_desc(),
            tab_sort: Sort::size_desc(),
            tree_ids: HashSet::new(),
            selected_tree: None,
            selected_tab: None,
            tab_view: BrowserTabsView::OpenTabs,
            titles: crate::open_titles::OpenTitles::default(),
            companion: None,
            companion_at: None,
            companion_error: None,
            later_urls: HashSet::new(),
            confirm_helpers: false,
            later_count: 0,
        }
    }
}
