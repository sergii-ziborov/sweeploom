//! Clicks on the map through the whole app path (`chrome::draw`), so nothing
//! between the pointer and the modal can swallow them: a click on a node, on
//! a label and on a band opens its modal; Ctrl+click keeps the direct jumps.

use std::sync::Arc;

use eframe::egui::{self, Event, Id, Modifiers, PointerButton, Pos2, Rect, vec2};

use super::node::NodeRef;
use super::node_tests::{app_with_flows, texts};
use super::sankey_paint::{Hit, Scene, hit_test};
use crate::app::SweepLoomApp;
use crate::nav::Nav;
use crate::top_tabs::NetView;

/// The whole app window on the Network screen, driven frame by frame.
pub(super) struct Window {
    pub(super) ctx: egui::Context,
    pub(super) app: SweepLoomApp,
    time: f64,
}

impl Window {
    fn new() -> Self {
        Self::on(NetView::Map)
    }

    /// The window showing iew, settled.
    pub(super) fn on(view: NetView) -> Self {
        let mut app = app_with_flows(false);
        app.nav = Nav::Network;
        app.net.view = view;
        let ctx = egui::Context::default();
        ctx.style_mut(|style| {
            style.interaction.tooltip_delay = 0.0;
            style.interaction.show_tooltips_only_when_still = false;
        });
        let mut window = Self {
            ctx,
            app,
            time: 0.0,
        };
        for _ in 0..3 {
            window.frame(Vec::new(), Modifiers::NONE);
        }
        window
    }

    /// One frame of the whole window, as the running app draws it.
    pub(super) fn frame(&mut self, events: Vec<Event>, modifiers: Modifiers) -> String {
        self.time += 0.1;
        let input = egui::RawInput {
            screen_rect: Some(Rect::from_min_size(Pos2::ZERO, vec2(1360.0, 860.0))),
            time: Some(self.time),
            modifiers,
            events,
            ..egui::RawInput::default()
        };
        let app = &mut self.app;
        let output = self.ctx.run(input, |ctx| crate::chrome::draw(ctx, app));
        texts(&output)
    }

    fn scene(&self) -> Arc<Scene> {
        let id = Id::new(("sankey-last-scene", "map-screen"));
        self.ctx
            .data(|data| data.get_temp::<Arc<Scene>>(id))
            .expect("the map drew a scene")
    }

    /// Move to `at`, press and release.
    pub(super) fn click(&mut self, at: Pos2, modifiers: Modifiers) {
        self.clicks(at, modifiers, 1);
    }

    /// Move to `at`, then press and release `times` times in quick succession.
    pub(super) fn clicks(&mut self, at: Pos2, modifiers: Modifiers, times: usize) {
        let button = |pressed| Event::PointerButton {
            pos: at,
            button: PointerButton::Primary,
            pressed,
            modifiers,
        };
        self.frame(vec![Event::PointerMoved(at)], modifiers);
        for _ in 0..times {
            self.frame(vec![button(true)], modifiers);
            self.frame(vec![button(false)], modifiers);
        }
    }

    /// The node modal's subject, then close it.
    fn take_node(&mut self) -> Option<NodeRef> {
        self.frame(Vec::new(), Modifiers::NONE);
        let open = self.app.net.ui.node.take();
        self.frame(Vec::new(), Modifiers::NONE);
        open.map(|open| open.node)
    }
}

/// A point on a band of the scene.
fn band_point(scene: &Scene) -> Pos2 {
    let rect = scene.rect;
    let mut y = rect.top();
    while y < rect.bottom() {
        let mut x = rect.left();
        while x < rect.right() {
            let at = Pos2::new(x, y);
            if matches!(hit_test(scene, at), Some(Hit::Band(_))) {
                return at;
            }
            x += 4.0;
        }
        y += 4.0;
    }
    panic!("no band on the map");
}

#[test]
fn a_click_on_a_node_bar_or_label_opens_the_node_modal() {
    let mut window = Window::new();
    let scene = window.scene();
    assert!(!scene.model.nodes.is_empty());
    for col in 0..3 {
        let at = scene
            .model
            .nodes
            .iter()
            .position(|node| node.col == col && !node.other)
            .expect("node");
        for (what, point) in [
            ("bar", scene.layout.nodes[at].center()),
            ("label", scene.labels[at].center()),
        ] {
            window.click(point, Modifiers::NONE);
            let node = window.take_node();
            let wanted = match col {
                0 => matches!(node, Some(NodeRef::App { .. })),
                1 => matches!(node, Some(NodeRef::Service { .. })),
                _ => matches!(node, Some(NodeRef::Dest { .. })),
            };
            assert!(wanted, "col {col} {what} at {point:?}: {node:?}");
        }
    }
}

#[test]
fn a_click_on_a_band_opens_the_link_modal_in_the_same_frame_family() {
    let mut window = Window::new();
    let at = band_point(&window.scene());
    window.click(at, Modifiers::NONE);
    window.frame(Vec::new(), Modifiers::NONE);
    let text = window.frame(Vec::new(), Modifiers::NONE);
    let open = window.app.net.ui.node.clone().expect("the link modal");
    assert!(matches!(open.node, NodeRef::Link { .. }), "{:?}", open.node);
    assert_eq!(window.app.net.view, NetView::Map, "no jump to Flows");
    for expect in ["Link", "Details", "Connections", "Show in Flows", "Copy"] {
        assert!(text.contains(expect), "missing {expect:?} in {text}");
    }
}

#[test]
fn ctrl_click_keeps_the_direct_jumps() {
    let mut window = Window::new();
    let at = band_point(&window.scene());
    window.click(at, Modifiers::COMMAND);
    window.frame(Vec::new(), Modifiers::NONE);
    assert!(window.app.net.ui.node.is_none());
    assert_eq!(window.app.net.view, NetView::Flows);
    assert!(!window.app.net.ui.filter.is_empty());

    let mut window = Window::new();
    let scene = window.scene();
    let app = scene
        .model
        .nodes
        .iter()
        .position(|node| node.col == 0 && !node.other)
        .expect("app node");
    window.click(scene.layout.nodes[app].center(), Modifiers::COMMAND);
    window.frame(Vec::new(), Modifiers::NONE);
    assert!(
        window.app.inspect.is_open(),
        "Ctrl+click on an app inspects it"
    );
    assert!(window.app.net.ui.node.is_none());
}

/// A scene with more apps and services than the map has room for, so that
/// both fold into `Other (k)` nodes.
fn crowded_scene() -> Scene {
    let ctx = egui::Context::default();
    let mut found = None;
    let _ = ctx.run(egui::RawInput::default(), |ctx| {
        egui::CentralPanel::default().show(ctx, |ui| {
            found = Some(super::node_tests::scene(ui, 12, 12, 6));
        });
    });
    found.expect("a scene")
}

#[test]
fn a_band_of_a_folded_app_or_service_opens_the_folded_node_not_an_empty_link() {
    use super::sankey_click::{Click, click_of};
    let scene = crowded_scene();
    let model = &scene.model;
    let folded = |at: usize| model.nodes[at].other;
    let (mut by_app, mut by_service) = (0, 0);
    for (at, link) in model.links.iter().enumerate() {
        let click = click_of(&scene, Hit::Band(at), false);
        let Some(Click::Node(node)) = click else {
            panic!("a plain click on a band opens a modal: {click:?}");
        };
        if let NodeRef::Link { app, service, .. } = &node {
            assert!(
                !app.starts_with("Other (") && !service.starts_with("Other ("),
                "a link to {app} / {service} matches no connection"
            );
        }
        let second_stage = model.nodes[link.from].col == 1;
        if second_stage && folded(link.app) && !folded(link.from) && !folded(link.to) {
            by_app += 1;
            assert!(matches!(node, NodeRef::Other { col: 0, .. }), "{node:?}");
        }
        if second_stage && folded(link.from) && !folded(link.to) {
            by_service += 1;
            assert!(matches!(node, NodeRef::Other { col: 1, .. }), "{node:?}");
        }
    }
    assert!(by_app > 0, "the fixture has a stage-2 band of a folded app");
    assert!(by_service > 0, "and one of a folded service");
}
