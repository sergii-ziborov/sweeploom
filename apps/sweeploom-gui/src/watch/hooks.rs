//! The functions the rest of the app calls: screen, header tabs, badge and hooks.

use eframe::egui;

use super::{AlertId, WatchView};
use crate::app::SweepLoomApp;
use crate::icons::{Glyph, TabGlyph};
use crate::nav::{Dest, Nav};
use crate::top_tabs::{Badge, TabKey, TopTab};

/// The Watch screen. Stub: Packages is the former Advisories screen.
pub(crate) fn ui(app: &mut SweepLoomApp, ui: &mut egui::Ui) {
    if app.watch.view() == WatchView::Packages {
        crate::screens::ui_advisories(app, ui);
    } else {
        crate::widgets::caption(ui, "Watch is being built");
    }
}

/// Header tabs: Alerts, Rules and (full edition) Packages. Badges come with the engine.
pub(crate) fn top_tabs(app: &SweepLoomApp) -> (Vec<TopTab>, TabKey) {
    let tab = |view, glyph, label: &'static str, long: &'static str| {
        TopTab::plain(TabKey::Watch(view), Glyph::Tab(glyph), label, long)
    };
    let mut tabs = vec![
        tab(WatchView::Alerts, TabGlyph::Alert, "Alerts", "Alerts"),
        tab(WatchView::Rules, TabGlyph::Rules, "Rules", "Rules"),
    ];
    let mut view = app.watch.view();
    if crate::edition::STORE {
        // The App Store edition does not query OSV.
        if view == WatchView::Packages {
            view = WatchView::Alerts;
        }
    } else {
        tabs.push(tab(
            WatchView::Packages,
            TabGlyph::Package,
            "Packages",
            "Package advisories",
        ));
    }
    (tabs, TabKey::Watch(view))
}

/// Switch the Watch tab.
pub(crate) fn pick_tab(app: &mut SweepLoomApp, view: WatchView) {
    app.watch.set_view(view);
}

/// Pill for the sidebar item. Stub: none.
pub(crate) fn sidebar_badge(_app: &SweepLoomApp) -> Option<Badge> {
    None
}

/// Settings › Background row for Watch. Stub: nothing.
pub(crate) fn settings_row(_app: &mut SweepLoomApp, _ui: &mut egui::Ui) {}

/// New-High banner and the Undo toast. Stub: nothing.
pub(crate) fn toast(_ctx: &egui::Context, _app: &mut SweepLoomApp) {}

/// Close the node modal and the Inspector, go to Watch › Alerts and select `id`.
pub(crate) fn open_alert(app: &mut SweepLoomApp, id: AlertId) {
    app.go(Dest::Screen(Nav::Watch));
    app.watch.set_view(WatchView::Alerts);
    app.watch.select(id);
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn tabs_round_trip_and_store_drops_packages() {
        let mut app = crate::app::for_tests();
        app.nav = Nav::Watch;
        let (tabs, selected) = top_tabs(&app);
        assert_eq!(selected, TabKey::Watch(WatchView::Alerts));
        let keys: Vec<_> = tabs.iter().map(|tab| tab.key).collect();
        assert_eq!(keys.len(), if crate::edition::STORE { 2 } else { 3 });
        assert_eq!(
            keys.contains(&TabKey::Watch(WatchView::Packages)),
            !crate::edition::STORE
        );
        for key in keys {
            let TabKey::Watch(view) = key else {
                panic!("not a Watch tab");
            };
            pick_tab(&mut app, view);
            assert_eq!(app.watch.view(), view);
        }
    }

    #[test]
    fn open_alert_lands_on_the_alerts_tab_with_the_alert_selected() {
        let mut app = crate::app::for_tests();
        app.nav = Nav::Settings;
        app.watch.set_view(WatchView::Rules);
        let id = AlertId::new("net.beacon", "x", "y");
        open_alert(&mut app, id);
        assert_eq!(app.nav, Nav::Watch);
        assert_eq!(app.watch.view(), WatchView::Alerts);
        assert_eq!(app.watch.selected(), Some(id));
        assert!(!app.inspect.is_open());
    }

    #[test]
    fn the_watch_screen_draws_under_chrome_on_every_tab() {
        let ctx = egui::Context::default();
        let mut app = crate::app::for_layout_tests();
        app.nav = Nav::Watch;
        for view in [WatchView::Alerts, WatchView::Rules, WatchView::Packages] {
            app.watch.set_view(view);
            for _ in 0..2 {
                let input = egui::RawInput {
                    screen_rect: Some(egui::Rect::from_min_size(
                        egui::Pos2::ZERO,
                        egui::vec2(1360.0, 860.0),
                    )),
                    ..egui::RawInput::default()
                };
                let _ = ctx.run(input, |ctx| crate::chrome::draw(ctx, &mut app));
            }
        }
        assert!(app.advisory_rx.is_none(), "drawing must not start a check");
    }
}
