//! What the Alerts tab does when the user asks for something.

use std::time::Instant;

use eframe::egui;

use super::ui_state::{Act, UNDO_FOR};
use super::{AlertId, WatchView};
use crate::app::SweepLoomApp;
use crate::inspect::{InspectTab, Subject};
use crate::nav::{Dest, Nav};
use crate::top_tabs::{NetView, TabKey};

/// Dismiss an alert and offer Undo for a few seconds.
pub(super) fn dismiss(app: &mut SweepLoomApp, id: AlertId) {
    app.watch.dismiss(id);
    app.watch.ui.undo_until = Some(Instant::now() + UNDO_FOR);
}

/// Apply one request.
pub(super) fn apply(app: &mut SweepLoomApp, ctx: &egui::Context, act: Act) {
    match act {
        Act::Select(id) => app.watch.select(id),
        Act::Back => app.watch.ui.detail = false,
        Act::Rules => app.watch.set_view(WatchView::Rules),
        Act::Dismiss(id) => dismiss(app, id),
        Act::Restore(id) => app.watch.restore(id),
        Act::Mute(id, all) => {
            app.watch.mute(id, all);
            app.watch.ui.undo_until = None;
        }
        Act::Inspect(key) => app
            .inspect
            .open(Subject::Process(key), InspectTab::Overview, None),
        Act::Connections(filter, listeners) => {
            app.go(Dest::Screen(Nav::Network));
            app.net.ui.filter = filter;
            app.net.ui.listeners |= listeners;
            crate::top_tabs::pick(app, TabKey::Network(NetView::Flows));
        }
        Act::Reveal(path) => app.reveal_paths(&[path]),
        Act::Copy(text) => ctx.copy_text(text),
        Act::Session(id) => app
            .inspect
            .open(Subject::Session(id), InspectTab::Overview, None),
        Act::Toggle(key) => {
            let open = &mut app.watch.ui.open_groups;
            if !open.remove(&key) {
                open.insert(key);
            }
        }
    }
}

/// Undo the last dismissal and close the toast.
pub(super) fn undo(app: &mut SweepLoomApp) {
    app.watch.undo_dismiss();
    app.watch.ui.undo_until = None;
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::watch::types::AlertState;

    fn app_with_alert() -> (SweepLoomApp, AlertId) {
        let mut app = crate::app::for_tests();
        let alerts = crate::watch::demo::alerts(&[], &[]);
        let id = alerts[0].id;
        app.watch.inject_fake(alerts);
        (app, id)
    }

    #[test]
    fn dismiss_offers_undo_and_undo_restores() {
        let (mut app, id) = app_with_alert();
        let ctx = egui::Context::default();
        apply(&mut app, &ctx, Act::Select(id));
        assert_eq!(app.watch.selected(), Some(id));
        apply(&mut app, &ctx, Act::Dismiss(id));
        assert!(app.watch.alert(id).unwrap().state.is_dismissed());
        assert!(app.watch.ui.undo_live(Instant::now()));
        undo(&mut app);
        assert!(!app.watch.alert(id).unwrap().state.is_dismissed());
        assert!(!app.watch.ui.undo_live(Instant::now()));
        apply(&mut app, &ctx, Act::Dismiss(id));
        apply(&mut app, &ctx, Act::Restore(id));
        assert_eq!(app.watch.alert(id).unwrap().state, AlertState::Seen);
    }

    #[test]
    fn show_connections_goes_to_flows_with_a_filter() {
        let (mut app, _) = app_with_alert();
        let ctx = egui::Context::default();
        apply(
            &mut app,
            &ctx,
            Act::Connections("updater.exe".to_owned(), false),
        );
        assert_eq!(app.nav, Nav::Network);
        assert_eq!(app.net.view, NetView::Flows);
        assert_eq!(app.net.ui.filter, "updater.exe");
        assert!(!app.net.ui.listeners);
        apply(
            &mut app,
            &ctx,
            Act::Connections("updater.exe".to_owned(), true),
        );
        assert!(
            app.net.ui.listeners,
            "a listener alert must show its listener"
        );
    }

    #[test]
    fn muting_hides_the_alerts_of_that_app() {
        let (mut app, id) = app_with_alert();
        let ctx = egui::Context::default();
        apply(&mut app, &ctx, Act::Mute(id, false));
        assert_eq!(app.watch.mutes().len(), 1);
        assert!(app.watch.alert(id).unwrap().state.is_dismissed());
        assert!(!app.watch.ui.undo_live(Instant::now()));
    }
}
