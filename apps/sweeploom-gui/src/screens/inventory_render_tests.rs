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
            if nav == Nav::Startup {
                assert!(text.contains("Scope"), "{text}");
                assert!(!text.contains("Source / scope"), "{text}");
                assert!(text.contains("helper.exe"), "{text}");
            }
            assert!(!text.contains("--background"));
        }
    }
}

#[test]
fn shared_inventory_cells_expose_readable_content_and_state() {
    let ctx = egui::Context::default();
    crate::theme::apply(&ctx, crate::prefs::ThemeMode::Dark, 1.0);
    let mut text = String::new();
    for _ in 0..2 {
        let output = ctx.run(egui::RawInput::default(), |ctx| {
            egui::CentralPanel::default().show(ctx, |ui| {
                super::inventory_view::primary_cell(
                    ui,
                    crate::icons::Glyph::History,
                    "Plaud",
                    "Plaud.exe",
                    "ai.plaud.desktop.plaud",
                );
                super::inventory_view::state(ui, "Running", crate::theme::Tone::Ok);
            });
        });
        text.clear();
        for clipped in &output.shapes {
            collect(&clipped.shape, &mut text);
        }
    }
    assert!(
        text.contains("Plaud") && text.contains("Plaud.exe"),
        "{text}"
    );
    assert!(text.contains("Running"), "{text}");
}

#[test]
fn inventory_detail_shell_has_inspector_header_tabs_and_footer() {
    let ctx = egui::Context::default();
    crate::theme::apply(&ctx, crate::prefs::ThemeMode::Dark, 1.0);
    let mut open = true;
    let mut tab = super::inventory_view::DetailTab::Overview;
    let model = super::inventory_detail::DetailModel {
        glyph: crate::icons::Glyph::History,
        title: "Plaud".to_owned(),
        subtitle: "ai.plaud.desktop.plaud".to_owned(),
        status: Some("Running".to_owned()),
        chips: vec![("Registry · Run".to_owned(), crate::theme::Tone::Info)],
        executable: None,
    };
    let mut text = String::new();
    for _ in 0..3 {
        let output = ctx.run(egui::RawInput::default(), |ctx| {
            egui::CentralPanel::default().show(ctx, |ui| {
                super::inventory_detail::show(
                    ui,
                    "test-inventory-detail",
                    &mut open,
                    &model,
                    &mut tab,
                    |ui, tab, section| match section {
                        super::inventory_detail::DetailSection::Body => {
                            ui.label(format!("Body content · {tab:?}"));
                        }
                        super::inventory_detail::DetailSection::Footer => {
                            let _ = ui.button("Show in File Explorer");
                        }
                    },
                );
            });
        });
        text.clear();
        for clipped in &output.shapes {
            collect(&clipped.shape, &mut text);
        }
    }
    assert!(
        text.contains("Plaud") && text.contains("ai.plaud.desktop.plaud"),
        "{text}"
    );
    assert!(
        text.contains("Overview") && text.contains("Resources"),
        "{text}"
    );
    assert!(text.contains("Body content · Overview"), "{text}");
    assert!(text.contains("Show in File Explorer"), "{text}");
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
    assert!(text.contains("No live process"), "{text}");
    assert!(
        text.contains("Not running or no matching process was observed."),
        "{text}"
    );

    let mut services = crate::app::for_layout_tests();
    services.nav = Nav::Services;
    services.services.selected = Some("Dnscache".to_owned());
    let (_, text) = draw(&mut services, vec2(1114.0, 770.0));
    assert!(text.contains("Overview") && text.contains("Resources"));
    assert!(text.contains("What this service does"), "{text}");
    assert!(text.contains("Executable"), "{text}");
    assert!(text.contains("Show in File Explorer"), "{text}");
    assert!(text.contains("Dependencies") && text.contains("Tcpip"));
    assert!(!text.contains("Current host resources"));
    services.services.detail_tab = super::inventory_view::DetailTab::Resources;
    let (_, text) = draw(&mut services, vec2(620.0, 512.0));
    assert!(
        text.contains("Shared host resources · host total"),
        "{text}"
    );
}
