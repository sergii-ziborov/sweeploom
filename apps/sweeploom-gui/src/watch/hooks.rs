//! The functions the rest of the app calls: screen, header tabs, badge and hooks.

use eframe::egui;

use super::{AlertId, WatchView};
use crate::app::SweepLoomApp;
use crate::icons::{Glyph, TabGlyph};
use crate::nav::{Dest, Nav};
use crate::top_tabs::{Badge, BadgeKind, TabKey, TopTab};

/// The Watch screen. Packages is the former Advisories screen.
pub(crate) fn ui(app: &mut SweepLoomApp, ui: &mut egui::Ui) {
    match app.watch.view() {
        WatchView::Alerts => super::ui_alerts::show(app, ui),
        WatchView::Rules => super::ui_rules::show(app, ui),
        WatchView::Packages => crate::screens::ui_advisories(app, ui),
    }
}

/// New High and Medium alerts, as a Warn pill. None when there are none.
fn new_badge(app: &SweepLoomApp) -> Option<Badge> {
    let n = app.watch.new_count();
    (n > 0 && !crate::edition::STORE).then(|| Badge {
        text: n.to_string(),
        kind: BadgeKind::Warn,
    })
}

/// Header tabs: Alerts, Rules and (full edition) Packages.
pub(crate) fn top_tabs(app: &SweepLoomApp) -> (Vec<TopTab>, TabKey) {
    let tab = |view, glyph, label: &'static str, long: &'static str| {
        TopTab::plain(TabKey::Watch(view), Glyph::Tab(glyph), label, long)
    };
    let mut alerts = tab(WatchView::Alerts, TabGlyph::Alert, "Alerts", "Alerts");
    if let Some(badge) = new_badge(app) {
        alerts.tip = format!("Alerts \u{b7} {} new", badge.text);
        alerts.badge = Some(badge);
    }
    let mut tabs = vec![
        alerts,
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

/// Pill for the sidebar item: the same count as the Alerts tab.
pub(crate) fn sidebar_badge(app: &SweepLoomApp) -> Option<Badge> {
    new_badge(app)
}

/// Settings › Background row for Watch. Hidden in the App Store edition.
/// S places the call in the Background settings pane.
#[allow(dead_code)]
pub(crate) fn settings_row(app: &mut SweepLoomApp, ui: &mut egui::Ui) {
    if crate::edition::STORE {
        return;
    }
    let (mut live, mut tray) = (app.prefs.watch_live, app.prefs.watch_background);
    let a = crate::widgets::check_label(
        ui,
        &mut live,
        "Watch for suspicious activity while SweepLoom is open",
    );
    let b = crate::widgets::check_label(
        ui,
        &mut tray,
        "Keep watching from the tray (light check every 30 s; no file checks)",
    );
    if a.changed() || b.changed() {
        app.prefs.watch_live = live;
        app.prefs.watch_background = tray;
        app.persist_prefs();
    }
}

/// New-High banner and the Undo toast.
pub(crate) fn toast(ctx: &egui::Context, app: &mut SweepLoomApp) {
    super::ui_toast::show(ctx, app);
}

/// Close the node modal and the Inspector, go to Watch › Alerts and select `id`.
pub(crate) fn open_alert(app: &mut SweepLoomApp, id: AlertId) {
    app.go(Dest::Screen(Nav::Watch));
    app.watch.set_view(WatchView::Alerts);
    // The alert must be in the list the user lands on.
    let state = &mut app.watch.ui;
    state.sev = super::ui_state::SevFilter::All;
    state.family = None;
    state.search.clear();
    app.watch.select(id);
}

/// Go to Watch › Rules with the catalog row of rule `id` open.
pub(crate) fn open_rule(app: &mut SweepLoomApp, id: &'static str) {
    app.go(Dest::Screen(Nav::Watch));
    app.watch.set_view(WatchView::Rules);
    let state = &mut app.watch.ui;
    state.pane = super::ui_state::RulesPane::Rules;
    state.rule = Some(id);
    state.rule_detail = true;
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn open_rule_lands_on_the_rules_tab_with_the_row_open() {
        let mut app = crate::app::for_tests();
        app.nav = Nav::Network;
        open_rule(&mut app, "net.listen_any");
        assert_eq!(app.nav, Nav::Watch);
        assert_eq!(app.watch.view(), WatchView::Rules);
        assert_eq!(app.watch.ui.rule, Some("net.listen_any"));
    }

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
        assert!(app.advisory.rx.is_none(), "drawing must not start a check");
    }
}
