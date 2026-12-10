//! Background jobs behind the Disks screen: snapshot, health and the file map. Owner: D1.
//!
//! **Stub.** D1 puts the threads, stop flags, debounce and auto-refresh rules of section 9 here.

/// What is running now, for toolbars and badges.
#[derive(Clone, Debug, PartialEq, Eq)]
pub(crate) struct JobProgress {
    /// Short text such as "Placing files".
    pub label: String,
    /// Items done.
    pub done: u32,
    /// Items in all.
    pub total: u32,
    /// The job can be cancelled.
    pub cancellable: bool,
}
