//! Overview clicks (addendum 4.1, 11.3): every tile opens its own metric modal, Worth a look opens
//! the Inspector or the Disk modal, and `app.nav` stays on the Overview for all of them.

use std::path::PathBuf;

use super::list::{Go, follow};
use super::{Pick, apply, tiles};
use crate::chrome::layout_fixtures::busy_app;
use crate::nav::{Dest, Nav};
use crate::vitals::{Focus, Tab, Vital};
use crate::widgets::cpu_cores::CoreHistory;

#[test]
fn every_tile_opens_its_modal_in_tile_order_and_the_screen_stays() {
    let mut app = busy_app(16);
    app.nav = Nav::Overview;
    let picks: Vec<Pick> = tiles::overview_cards(&app, &CoreHistory::default())
        .into_iter()
        .map(|(_, pick)| pick)
        .collect();
    let mut opened = Vec::new();
    let mut tabs = Vec::new();
    for pick in picks {
        apply(&mut app, pick);
        assert_eq!(app.nav, Nav::Overview, "a tile never changes the screen");
        if let Some((vital, tab)) = app.vitals.current() {
            opened.push(vital);
            tabs.push(tab);
        }
        app.vitals.close();
    }
    let mut want = if crate::edition::STORE {
        vec![Vital::Memory, Vital::Cpu, Vital::Disk, Vital::Network]
    } else {
        vec![
            Vital::Memory,
            Vital::Cpu,
            Vital::Disk,
            Vital::Network,
            Vital::Idle,
        ]
    };
    if app.vitals.gpu_present() && !crate::edition::STORE {
        want.push(Vital::Gpu);
        if app.vitals.npu_present() {
            // The NPU tile comes last and opens the GPU modal on its own tab.
            want.push(Vital::Gpu);
        }
    }
    assert_eq!(opened, want);
    let npu_tile = app.vitals.npu_present() && !crate::edition::STORE;
    for (i, tab) in tabs.iter().enumerate() {
        let last_npu = npu_tile && i + 1 == tabs.len();
        let expect = if last_npu {
            Tab::Npu
        } else {
            opened[i].first_tab()
        };
        assert_eq!(*tab, expect);
    }
}

#[test]
fn card_and_segment_picks_open_the_named_tab_and_focus() {
    let mut app = busy_app(16);
    app.nav = Nav::Overview;
    let session = app.sessions[0].id;
    let cases = [
        (
            Pick::Vital(Vital::Cpu, Some(Tab::Cores), Focus::Core(3)),
            Vital::Cpu,
            Tab::Cores,
        ),
        (
            Pick::Vital(Vital::Memory, Some(Tab::Apps), Focus::Session(session)),
            Vital::Memory,
            Tab::Apps,
        ),
        (
            Pick::Vital(
                Vital::Disk,
                Some(Tab::Locations),
                Focus::Path(PathBuf::from("C:\\work")),
            ),
            Vital::Disk,
            Tab::Locations,
        ),
    ];
    for (pick, vital, tab) in cases {
        let focus = match &pick {
            Pick::Vital(_, _, focus) => focus.clone(),
            Pick::Dest(_) => Focus::None,
        };
        apply(&mut app, pick);
        assert_eq!(app.vitals.current(), Some((vital, tab)));
        assert_eq!(app.vitals.focus(), Some(&focus));
        assert_eq!(app.nav, Nav::Overview);
    }
    apply(&mut app, Pick::Dest(Dest::Screen(Nav::Browser)));
    assert_eq!(
        app.nav,
        Nav::Browser,
        "the Browser row still names its screen"
    );
    assert!(!app.vitals.is_open(), "navigating closes the modal");
}

#[test]
fn worth_a_look_rows_open_the_inspector_or_the_disk_modal() {
    let mut app = busy_app(16);
    app.nav = Nav::Overview;
    let session = app.sessions[2].id;
    follow(&mut app, Go::Session(session));
    assert!(app.inspect.is_open(), "a session row opens the Inspector");
    assert_eq!(app.nav, Nav::Overview, "not Sessions any more");
    assert_eq!(app.selected_session, Some(session));
    app.inspect.close();
    let path = app.review[0].candidate.path.clone();
    follow(&mut app, Go::Reclaim(path.clone()));
    assert_eq!(app.vitals.current(), Some((Vital::Disk, Tab::Reclaim)));
    assert_eq!(app.vitals.focus(), Some(&Focus::Path(path)));
    assert_eq!(app.nav, Nav::Overview);
    follow(&mut app, Go::Dest(Dest::ProjectOutput));
    assert_ne!(
        app.nav,
        Nav::Overview,
        "a row that names its screen goes there"
    );
    assert!(!app.vitals.is_open());
}
