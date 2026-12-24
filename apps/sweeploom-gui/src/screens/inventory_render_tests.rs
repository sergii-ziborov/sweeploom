//! Headless viewport checks for both read-only Workspace inventories.

use eframe::egui::{self, Pos2, Rect, Shape, vec2};

use crate::app::SweepLoomApp;
use crate::nav::Nav;
use crate::widgets::fit;

fn collect(shape: &Shape, out: &mut String) {
    match shape {
        Shape::Text(text) => {
            out.push_str(text.galley.text());
            out.push('\n');
        }
        Shape::Vec(shapes) => shapes.iter().for_each(|shape| collect(shape, out)),
        _ => {}
    }
}

fn draw(app: &mut SweepLoomApp, content: egui::Vec2) -> (fit::PageFit, String) {
    let ctx = egui::Context::default();
    crate::theme::apply(&ctx, crate::prefs::ThemeMode::Dark, 1.0);
    let window = content + vec2(260.0, 88.0);
    let mut text = String::new();
    for _ in 0..3 {
        let input = egui::RawInput {
            screen_rect: Some(Rect::from_min_size(Pos2::ZERO, window)),
            ..egui::RawInput::default()
        };
        let output = ctx.run(input, |ctx| crate::chrome::draw(ctx, app));
        text.clear();
        for clipped in &output.shapes {
            collect(&clipped.shape, &mut text);
        }
    }
    (fit::last(&ctx).unwrap_or_default(), text)
}

#[test]
fn inventories_fit_and_scroll_at_the_smallest_and_wide_sizes() {
    for nav in [Nav::Startup, Nav::Services] {
        for content in [vec2(620.0, 512.0), vec2(1114.0, 770.0)] {
            let mut app = crate::app::for_layout_tests();
            app.nav = nav;
            let (page, text) = draw(&mut app, content);
            assert!(!page.fallback && page.overflow <= 1.0, "{nav:?} {page:?}");
            assert!(page.trailing, "{nav:?} must leave room for its own results");
            assert!(text.contains("Refresh"));
            assert!(text.contains(if nav == Nav::Startup {
                "Startup application"
            } else {
                "Windows service example"
            }));
            assert!(text.contains(if nav == Nav::Startup {
                "Enabled"
            } else {
                "Automatic start"
            }));
            assert!(text.contains("Running"));
            assert!(!text.contains("--background"));
        }
    }
}

#[test]
fn details_explain_sources_hosts_and_resources_without_fake_metrics() {
    let mut startup = crate::app::for_layout_tests();
    startup.nav = Nav::Startup;
    startup.startup.selected = Some("fixture:startup:0".to_owned());
    let (_, text) = draw(&mut startup, vec2(620.0, 512.0));
    assert!(text.contains("Overview") && text.contains("Resources"));
    assert!(
        text.contains("Source ID") && text.contains("Registry · Run"),
        "{text}"
    );
    assert!(text.contains("Executable") && !text.contains("Current process resources"));
    startup.startup.detail_tab = super::inventory_view::DetailTab::Resources;
    let (_, text) = draw(&mut startup, vec2(620.0, 512.0));
    assert!(text.contains("Current process resources"), "{text}");

    let mut services = crate::app::for_layout_tests();
    services.nav = Nav::Services;
    services.services.selected = Some("Dnscache".to_owned());
    let (_, text) = draw(&mut services, vec2(620.0, 512.0));
    assert!(text.contains("Overview") && text.contains("Resources"));
    assert!(text.contains("What this service does"), "{text}");
    assert!(text.contains("Dependencies") && text.contains("Tcpip"));
    assert!(!text.contains("Current host resources"));
    services.services.detail_tab = super::inventory_view::DetailTab::Resources;
    let (_, text) = draw(&mut services, vec2(620.0, 512.0));
    assert!(
        text.contains("Shared host resources · host total"),
        "{text}"
    );
}
