//! Browser screen pane state.

use std::collections::HashSet;

use sweeploom_core::{ProcessKey, SessionId};

use crate::sort::Sort;

/// Sub-view on the Browser screen.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, Hash)]
pub enum BrowserPane {
    /// Visible browser windows and their pages.
    #[default]
    Pages,
    /// Browser processes, as a tree or a flat table.
    Processes,
}

/// Process presentation inside the Processes pane.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, Hash)]
pub enum ProcessView {
    /// Browser-session process trees.
    Tree,
    /// Individual browser and helper processes.
    #[default]
    Flat,
}

/// Stable identity of a page in its browser window's tab strip.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash)]
pub struct PageKey {
    pub pid: u32,
    pub window: usize,
    pub ordinal: usize,
}

/// Selection and sort for Browser.
pub struct BrowserUi {
    /// Visible pane.
    pub pane: BrowserPane,
    /// Process presentation inside Processes.
    pub process_view: ProcessView,
    /// Process table sort.
    pub tree_sort: Sort,
    /// Tab table sort.
    pub tab_sort: Sort,
    /// Stoppable trees checked for helper stop.
    pub tree_ids: HashSet<SessionId>,
    /// Row opened for member details.
    pub selected_tree: Option<SessionId>,
    /// Process opened on the Processes pane.
    pub selected_tab: Option<ProcessKey>,
    /// Visible window titles, independent of the Inspector's reader.
    pub titles: crate::open_titles::OpenTitles,
    /// Window groups collapsed on Pages.
    pub collapsed_pages: HashSet<(u32, usize)>,
    /// Page selected on Pages.
    pub selected_page: Option<PageKey>,
    /// Confirm stop helpers.
    pub confirm_helpers: bool,
}

impl Default for BrowserUi {
    fn default() -> Self {
        Self {
            pane: BrowserPane::default(),
            process_view: ProcessView::default(),
            tree_sort: Sort::size_desc(),
            tab_sort: Sort::size_desc(),
            tree_ids: HashSet::new(),
            selected_tree: None,
            selected_tab: None,
            titles: crate::open_titles::OpenTitles::default(),
            collapsed_pages: HashSet::new(),
            selected_page: None,
            confirm_helpers: false,
        }
    }
}
