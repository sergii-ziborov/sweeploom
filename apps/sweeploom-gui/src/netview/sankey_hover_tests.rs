//! Hover and clicks still work on the map: the tooltip keeps its text and gains
//! the click hint, and a click reaches the caller as `Click`.

use std::time::{Duration, UNIX_EPOCH};

use eframe::egui::{self, Event, Modifiers, PointerButton, Pos2, Rect, vec2};

use super::ctx::NetCtx;
use super::fixtures;
use super::node::NodeRef;
use super::node_tests::{scene, texts};
use super::sankey_click::Click;
use super::sankey_paint::Hit;
use super::sankey_paths::Weight;
use super::sankey_tip::hint;
use super::sankey_view;

#[test]
fn the_hint_says_what_a_click_does() {
    let ctx = egui::Context::default();
    let _ = ctx.run(egui::RawInput::default(), |ctx| {
        egui::CentralPanel::default().show(ctx, |ui| {
            let scene = scene(ui, 3, 3, 4);
            let at = |col: usize| {
                (scene.model.nodes.iter())
                    .position(|n| n.col == col)
                    .expect("node")
            };
            let modifier = if cfg!(target_os = "macos") {
                "Cmd"
            } else {
                "Ctrl"
            };
            assert_eq!(
                hint(&scene, Hit::Node(at(0))),
                format!("Click for details \u{00b7} {modifier}+click to inspect")
            );
            assert_eq!(hint(&scene, Hit::Node(at(1))), "Click for details");
            assert_eq!(hint(&scene, Hit::Node(at(2))), "Click for details");
            assert_eq!(
                hint(&scene, Hit::Band(0)),
                format!("Click for details \u{00b7} {modifier}+click to show in Flows")
            );
        });
    });
}

struct Map {
    ctx: egui::Context,
    history: super::FlowHistory,
    time: f64,
}

impl Map {
    fn new() -> Self {
        let at = UNIX_EPOCH + Duration::from_secs(1_800_000_000);
        let ctx = egui::Context::default();
        ctx.style_mut(|style| {
            style.interaction.tooltip_delay = 0.0;
            style.interaction.show_tooltips_only_when_still = false;
        });
        let mut map = Self {
            ctx,
            history: fixtures::history_at(&fixtures::owners(), false, at),
            time: 0.0,
        };
        map.frame(Vec::new(), Modifiers::NONE);
        map
    }

    /// One frame of the map: everything painted, and the click it returned.
    fn frame(&mut self, events: Vec<Event>, modifiers: Modifiers) -> (String, Option<Click>) {
        self.time += 0.1;
        let input = egui::RawInput {
            screen_rect: Some(Rect::from_min_size(Pos2::ZERO, vec2(900.0, 520.0))),
            time: Some(self.time),
            modifiers,
            events,
            ..egui::RawInput::default()
        };
        let mut click = None;
        let history = &self.history;
        let output = self.ctx.run(input, |ctx| {
            egui::CentralPanel::default().show(ctx, |ui| {
                let net = NetCtx::new(history, None, None);
                click = sankey_view::show(ui, &net, "hover-test", Weight::Connections, true, false);
            });
        });
        (texts(&output), click)
    }

    /// The first grid point whose tooltip passes `wanted`.
    fn find(&mut self, wanted: impl Fn(&str) -> bool) -> Pos2 {
        for y in (40..500).step_by(10) {
            for x in (10..890).step_by(10) {
                let at = Pos2::new(x as f32, y as f32);
                self.frame(vec![Event::PointerMoved(at)], Modifiers::NONE);
                let (text, _) = self.frame(Vec::new(), Modifiers::NONE);
                if wanted(&text) {
                    return at;
                }
            }
        }
        panic!("no such tooltip on the map");
    }

    /// Press and release at `at`; the click the map returned.
    fn click(&mut self, at: Pos2, modifiers: Modifiers) -> Option<Click> {
        let button = |pressed| Event::PointerButton {
            pos: at,
            button: PointerButton::Primary,
            pressed,
            modifiers,
        };
        self.frame(vec![Event::PointerMoved(at)], modifiers);
        self.frame(vec![button(true)], modifiers);
        self.frame(vec![button(false)], modifiers).1
    }
}

fn node_tooltip(text: &str) -> bool {
    text.contains("Click for details") && text.contains("connections (")
}

#[test]
fn hovering_a_node_or_a_band_shows_the_tooltip_with_its_hint() {
    let mut map = Map::new();
    map.find(node_tooltip);
    map.find(|text| text.contains("to show in Flows") && text.contains('\u{203a}'));
}

#[test]
fn a_click_on_a_node_opens_its_modal_and_ctrl_click_on_an_app_inspects_it() {
    let mut map = Map::new();
    let any = map.find(node_tooltip);
    let click = map.click(any, Modifiers::NONE);
    assert!(matches!(click, Some(Click::Node(_))), "{click:?}");
    let app = map.find(|text| {
        text.contains("Ctrl+click to inspect") || text.contains("Cmd+click to inspect")
    });
    assert!(matches!(
        map.click(app, Modifiers::NONE),
        Some(Click::Node(NodeRef::App { .. }))
    ));
    assert!(matches!(
        map.click(app, Modifiers::COMMAND),
        Some(Click::InspectApp(_))
    ));
}

#[test]
fn a_click_on_a_band_opens_its_link_and_ctrl_click_filters_the_flows() {
    let mut map = Map::new();
    let band = map.find(|text| text.contains("to show in Flows"));
    let click = map.click(band, Modifiers::NONE);
    assert!(
        matches!(click, Some(Click::Node(NodeRef::Link { .. }))),
        "{click:?}"
    );
    let click = map.click(band, Modifiers::COMMAND);
    assert!(matches!(click, Some(Click::Band { .. })), "{click:?}");
    assert!(click.and_then(|c| c.filter()).is_some());
}
