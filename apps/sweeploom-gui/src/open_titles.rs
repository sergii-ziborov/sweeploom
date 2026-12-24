//! Open window and browser tab titles for the session Inspector.
//!
//! The read runs on its own thread, never on the UI thread, with a time budget
//! inside `sweeploom_tabs`. The last result stays on screen while the next one
//! is read, and it is dropped when the app goes to the tray. Nothing is saved.

use std::time::{Duration, Instant};

use crossbeam_channel::{Receiver, bounded};
use eframe::egui;
use sweeploom_tabs::{Request, Titles};

/// Time a tab read may take before it is given up.
const BUDGET: Duration = Duration::from_secs(3);
/// A result older than this is read again while it is on screen.
pub(crate) const REFRESH: Duration = Duration::from_secs(5);

struct Stored {
    request: Request,
    titles: Titles,
    at: Instant,
}

/// The latest titles and the read in flight, if any.
#[derive(Default)]
pub(crate) struct OpenTitles {
    latest: Option<Stored>,
    pending: Option<Receiver<Stored>>,
    /// Shot tours show fixed titles and never read the real windows.
    pinned: bool,
}

impl OpenTitles {
    /// Ask for fresh titles of `request`. Starts a read when the last one is
    /// for other processes or older than `REFRESH`, and none is running.
    pub(crate) fn want(&mut self, ctx: &egui::Context, request: Request) -> Option<Duration> {
        self.take_finished();
        if self.pinned || self.pending.is_some() {
            return None;
        }
        if let Some(stored) = self
            .latest
            .as_ref()
            .filter(|stored| stored.request == request && stored.at.elapsed() < REFRESH)
        {
            return Some(REFRESH.saturating_sub(stored.at.elapsed()));
        }
        let (tx, rx) = bounded(1);
        let ctx = ctx.clone();
        let spawned = std::thread::Builder::new()
            .name("sweeploom-open-titles".to_owned())
            .spawn(move || {
                let titles = sweeploom_tabs::read(&request, BUDGET);
                let _ = tx.send(Stored {
                    request,
                    titles,
                    at: Instant::now(),
                });
                ctx.request_repaint();
            });
        if spawned.is_ok() {
            self.pending = Some(rx);
        }
        None
    }

    fn take_finished(&mut self) {
        let Some(rx) = &self.pending else {
            return;
        };
        match rx.try_recv() {
            Ok(mut stored) => {
                // A read that ran out of time found no tabs: keep the last ones.
                if stored.titles.timed_out
                    && let Some(old) = &self.latest
                {
                    stored.titles.tabs.clone_from(&old.titles.tabs);
                    stored.titles.unreadable = old.titles.unreadable;
                }
                self.latest = Some(stored);
                self.pending = None;
            }
            Err(crossbeam_channel::TryRecvError::Disconnected) => self.pending = None,
            Err(crossbeam_channel::TryRecvError::Empty) => {}
        }
    }

    /// The last result, even when it is a little stale.
    pub(crate) fn latest(&self) -> Option<&Titles> {
        self.latest.as_ref().map(|stored| &stored.titles)
    }

    /// Forget everything. Titles are not kept while the window is hidden.
    pub(crate) fn clear(&mut self) {
        if !self.pinned {
            self.latest = None;
        }
        self.pending = None;
    }

    /// Show `titles` and never read the real windows. For shot tours.
    #[cfg(debug_assertions)]
    pub(crate) fn pin(&mut self, titles: Titles) {
        self.pinned = true;
        self.latest = Some(Stored {
            request: Request::default(),
            titles,
            at: Instant::now(),
        });
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_new_store_has_nothing_and_is_not_loading() {
        let titles = OpenTitles::default();
        assert!(titles.latest().is_none() && titles.pending.is_none());
    }

    #[test]
    fn clear_drops_the_last_result_and_a_pending_read() {
        let mut titles = OpenTitles {
            latest: Some(Stored {
                request: Request::default(),
                titles: Titles::default(),
                at: Instant::now(),
            }),
            pending: Some(bounded(1).1),
            pinned: false,
        };
        titles.clear();
        assert!(titles.latest().is_none() && titles.pending.is_none());
    }

    #[test]
    fn a_fresh_store_returns_only_its_remaining_refresh_delay() {
        let mut titles = OpenTitles {
            latest: Some(Stored {
                request: Request::default(),
                titles: Titles::default(),
                at: Instant::now(),
            }),
            ..OpenTitles::default()
        };
        let delay = titles.want(&egui::Context::default(), Request::default());
        assert!(delay.is_some_and(|delay| delay > Duration::ZERO && delay <= REFRESH));
        assert!(titles.pending.is_none());
    }

    #[test]
    fn a_finished_read_replaces_the_last_result() {
        let (tx, rx) = bounded(1);
        let mut titles = OpenTitles {
            pending: Some(rx),
            ..OpenTitles::default()
        };
        tx.send(Stored {
            request: Request::default(),
            titles: Titles {
                unreadable: 3,
                ..Titles::default()
            },
            at: Instant::now(),
        })
        .expect("send");
        titles.take_finished();
        assert_eq!(titles.latest().map(|item| item.unreadable), Some(3));
        assert!(titles.pending.is_none());
    }
}
