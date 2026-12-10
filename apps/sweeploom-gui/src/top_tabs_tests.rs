use super::*;
use crate::native_cleanup::Pane;
use crate::nav::Dest;

const TABBED: [Nav; 9] = [
    Nav::Cleanup,
    Nav::Disks,
    Nav::Vault,
    Nav::History,
    Nav::Sessions,
    Nav::Network,
    Nav::Browser,
    Nav::Watch,
    Nav::Settings,
];

#[test]
fn every_tabbed_screen_declares_its_selected_tab() {
    for nav in TABBED {
        let mut app = crate::app::for_tests();
        app.nav = nav;
        let header = declare(&app);
        if crate::edition::STORE && matches!(nav, Nav::History | Nav::Sessions) {
            assert!(header.tabs.is_empty() && header.selected.is_none());
            continue;
        }
        let selected = header.selected.expect("a selected tab");
        assert!(header.tabs.iter().any(|tab| tab.key == selected), "{nav:?}");
        assert!(header.tabs.iter().all(|tab| !tab.label.is_empty()));
    }
}

#[test]
fn pick_round_trips_on_every_screen() {
    for nav in TABBED {
        let mut app = crate::app::for_tests();
        app.nav = nav;
        for tab in declare(&app).tabs {
            pick(&mut app, tab.key);
            assert_eq!(declare(&app).selected, Some(tab.key), "{nav:?}");
        }
    }
}

#[test]
fn cleanup_ends_with_explorer_and_store_drops_docker_and_xcode() {
    let mut app = crate::app::for_tests();
    app.nav = Nav::Cleanup;
    let header = declare(&app);
    let last = header.tabs.last().expect("tabs");
    assert_eq!(last.key, TabKey::Cleanup(CleanupTab::Explorer));
    let has = |pane| {
        header
            .tabs
            .iter()
            .any(|tab| tab.key == TabKey::Cleanup(CleanupTab::Source(pane)))
    };
    assert_eq!(has(Pane::Docker), !crate::edition::STORE);
    assert_eq!(has(Pane::Ios), !crate::edition::STORE);
    assert!(has(Pane::Caches));
}

#[test]
fn explorer_is_a_cleanup_tab_and_deep_links_land_on_it() {
    let mut app = crate::app::for_tests();
    app.go(Dest::Explorer);
    assert_eq!(app.nav, Nav::Cleanup);
    assert_eq!(
        declare(&app).selected,
        Some(TabKey::Cleanup(CleanupTab::Explorer))
    );
    assert!(declare(&app).help.starts_with("Folder inspector"));
    app.native_cleanup.apply_shot(0);
    assert!(!app.native_cleanup.shows_explorer());
    app.native_cleanup.apply_shot(8);
    assert!(app.native_cleanup.shows_explorer());
}

#[test]
fn tabless_screens_give_a_title_and_help() {
    for nav in [Nav::Overview, Nav::Ai] {
        let mut app = crate::app::for_tests();
        app.nav = nav;
        let header = declare(&app);
        assert!(header.tabs.is_empty() && header.selected.is_none());
        assert_eq!(header.title, nav.label());
        assert!(!header.help.is_empty(), "{nav:?}");
    }
}

#[test]
fn sessions_declare_three_tabs_and_cycle_wraps() {
    let mut app = crate::app::for_tests();
    app.nav = Nav::Sessions;
    let header = declare(&app);
    if crate::edition::STORE {
        assert!(
            header.tabs.is_empty(),
            "the store build shows a panel, not tabs"
        );
        return;
    }
    assert_eq!(header.tabs.len(), 3);
    assert_eq!(header.selected, Some(TabKey::Sessions(SessionsView::Dev)));
    pick(&mut app, TabKey::Sessions(SessionsView::AllApps));
    assert!(app.show_all_apps && !app.group_raw);
    cycle(&mut app, true);
    assert!(app.group_raw);
    cycle(&mut app, true);
    assert_eq!(
        declare(&app).selected,
        Some(TabKey::Sessions(SessionsView::Dev))
    );
    cycle(&mut app, false);
    assert!(app.group_raw);
}

#[test]
fn network_tabs_round_trip() {
    let mut app = crate::app::for_tests();
    app.nav = Nav::Network;
    pick(&mut app, TabKey::Network(NetView::Flows));
    assert_eq!(app.net.view, NetView::Flows);
}

#[test]
fn watch_and_settings_declare_their_tabs_and_help() {
    use crate::watch::WatchView;
    let mut app = crate::app::for_tests();
    app.nav = Nav::Watch;
    let header = declare(&app);
    assert_eq!(header.title, "Watch");
    assert_eq!(header.selected, Some(TabKey::Watch(WatchView::Alerts)));
    assert!(header.help.starts_with("Watch looks"));
    pick(&mut app, TabKey::Watch(WatchView::Rules));
    assert_eq!(
        declare(&app).selected,
        Some(TabKey::Watch(WatchView::Rules))
    );
    if !crate::edition::STORE {
        pick(&mut app, TabKey::Watch(WatchView::Packages));
        assert!(declare(&app).help.starts_with("Known vulnerabilities"));
    }
    app.nav = Nav::Settings;
    let header = declare(&app);
    assert_eq!(header.tabs.len(), if crate::edition::STORE { 5 } else { 6 });
    assert_eq!(
        header.selected,
        Some(TabKey::Settings(SettingsView::Appearance))
    );
    pick(&mut app, TabKey::Settings(SettingsView::About));
    assert_eq!(app.settings_view, SettingsView::About);
    cycle(&mut app, true);
    assert_eq!(app.settings_view, SettingsView::Appearance);
}

#[test]
fn vault_declares_items_drive_sync_and_pins_and_deep_links_land_on_them() {
    use crate::top_tabs::VaultView;
    let mut app = crate::app::for_tests();
    app.nav = Nav::Vault;
    let header = declare(&app);
    let labels: Vec<_> = header.tabs.iter().map(|tab| tab.label).collect();
    if crate::edition::STORE {
        assert_eq!(labels, ["Items", "Pins"]);
    } else {
        assert_eq!(labels, ["Items", "Drive Sync", "Pins"]);
    }
    assert_eq!(header.selected, Some(TabKey::Vault(VaultView::Items)));
    app.go(Dest::VaultView(VaultView::Pins));
    assert_eq!(app.nav, Nav::Vault);
    assert_eq!(declare(&app).selected, Some(TabKey::Vault(VaultView::Pins)));
    assert!(declare(&app).help.starts_with("Pinned repository"));
    if !crate::edition::STORE {
        pick(&mut app, TabKey::Vault(VaultView::Sync));
        assert!(declare(&app).help.starts_with("Copies chosen folders"));
    }
}

#[test]
fn settings_deep_links_open_the_vault_and_drive_sync_tabs() {
    let mut app = crate::app::for_tests();
    app.go(Dest::SettingsView(SettingsView::Vault));
    assert_eq!(app.nav, Nav::Settings);
    assert_eq!(
        declare(&app).selected,
        Some(TabKey::Settings(SettingsView::Vault))
    );
    app.go(Dest::SettingsView(SettingsView::DriveSync));
    let want = if crate::edition::STORE {
        SettingsView::Appearance
    } else {
        SettingsView::DriveSync
    };
    assert_eq!(declare(&app).selected, Some(TabKey::Settings(want)));
}
