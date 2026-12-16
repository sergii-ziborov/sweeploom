//! The metric stubs of Add-on M0 at the smallest window: Overview, Disks › Activity and every
//! metric modal open at 880x600 and fit, and nothing started a thread.

use super::*;
use crate::disks::DisksView;
use crate::vitals::{Focus, Vital};

#[test]
fn overview_activity_and_every_modal_stub_fit_880x600_and_start_no_thread() {
    let mut app = crate::app::for_layout_tests();
    let content = vec2(620.0, 512.0);
    let mut failures = Vec::new();
    failures.extend(check(&mut app, Nav::Overview, None, content));
    let activity = Some(TabKey::Disks(DisksView::Activity));
    failures.extend(check(&mut app, Nav::Disks, activity, content));
    for vital in Vital::ALL {
        for tab in vital
            .tabs_on(true)
            .iter()
            .copied()
            .chain([vital.first_tab()])
        {
            app.nav = Nav::Overview;
            app.vitals
                .open(vital, Some(tab), Focus::None, None, Nav::Overview);
            let fit = measure(&mut app, window(content), 1.0);
            if fit.fallback || fit.overflow > 1.0 {
                failures.push(format!(
                    "{vital:?}/{tab:?}: overflow {:.1}, fallback {}",
                    fit.overflow, fit.fallback
                ));
            }
            assert!(
                app.vitals.is_open(),
                "{vital:?}/{tab:?} stays open on its screen"
            );
        }
        app.vitals.close();
    }
    assert!(failures.is_empty(), "{}", failures.join("\n"));
    assert!(!app.vitals.is_sampling() && !app.disks.activity.is_recording());
    assert_eq!(
        app.gate.waiters(),
        0,
        "no recorder thread waits on the gate"
    );
    assert!(!app.gate.stopping());
    assert!(app.live_rx.is_none() && app.scan_rx.is_none());
}
