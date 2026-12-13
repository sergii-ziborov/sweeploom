//! The Network screens while the timeline shows a past moment: replayed
//! flows with ages from the shown time, the global pause, Watch marks as of
//! that time and the ghost of a selection that did not exist yet.

use std::time::SystemTime;

use eframe::egui::{self, Event, Modifiers, PointerButton, Pos2, Rect, Shape, Vec2, vec2};
use sweeploom_rewind::{FakeShape, FakeTimeline};

use super::ctx::NetCtx;
use super::flow_rows::{FlowSort, Query, build, rows_for};
use super::node_tests::texts;
use super::watch_at::WatchAt;
use crate::app::SweepLoomApp;
use crate::nav::Nav;
use crate::top_tabs::NetView;
use crate::watch::{Query as WatchQuery, demo};

/// A small made-up ten minutes: the story of the spec at a light size.
pub(super) fn timeline() -> FakeTimeline {
    let shape = FakeShape {
        procs: 24,
        flows: 10,
        ..FakeShape::default()
    };
    FakeTimeline::demo(SystemTime::now(), shape)
}

/// The whole window on a Network tab with the made-up timeline, frame by frame.
pub(super) struct Win {
    pub(super) ctx: egui::Context,
    pub(super) app: SweepLoomApp,
    pub(super) fake: FakeTimeline,
    size: Vec2,
    time: f64,
}

impl Win {
    pub(super) fn on(view: NetView, size: Vec2) -> Self {
        let mut app = crate::app::for_layout_tests();
        let fake = timeline();
        crate::rewind::inject_fake(&mut app, &fake);
        app.nav = Nav::Network;
        app.net.view = view;
        let mut win = Self {
            ctx: egui::Context::default(),
            app,
            fake,
            size,
            time: 0.0,
        };
        for _ in 0..3 {
            win.frame(Vec::new());
        }
        win
    }

    /// One frame of the running app: the timeline's work, then the window.
    pub(super) fn frame(&mut self, events: Vec<Event>) -> egui::FullOutput {
        self.time += 0.1;
        crate::rewind::frame(&mut self.app, &self.ctx);
        let input = egui::RawInput {
            screen_rect: Some(Rect::from_min_size(Pos2::ZERO, self.size)),
            time: Some(self.time),
            events,
            ..egui::RawInput::default()
        };
        let app = &mut self.app;
        self.ctx.run(input, |ctx| crate::chrome::draw(ctx, app))
    }

    /// Everything painted after the screen has settled.
    pub(super) fn text(&mut self) -> String {
        for _ in 0..2 {
            self.frame(Vec::new());
        }
        texts(&self.frame(Vec::new()))
    }

    /// Go `secs` seconds before the newest frame and let the moment arrive.
    pub(super) fn at(&mut self, secs: u64) {
        let at = self.fake.ago(secs);
        crate::rewind::seek(&mut self.app, at);
        for _ in 0..2 {
            self.frame(Vec::new());
        }
    }

    pub(super) fn click(&mut self, at: Pos2) {
        let button = |pressed| Event::PointerButton {
            pos: at,
            button: PointerButton::Primary,
            pressed,
            modifiers: Modifiers::NONE,
        };
        self.frame(vec![Event::PointerMoved(at)]);
        self.frame(vec![button(true)]);
        self.frame(vec![button(false)]);
    }
}

/// Where the first painted text that satisfies `want` sits.
pub(super) fn find_text(output: &egui::FullOutput, want: impl Fn(&str) -> bool) -> Option<Pos2> {
    fn walk(shape: &Shape, want: &dyn Fn(&str) -> bool) -> Option<Pos2> {
        match shape {
            Shape::Text(text) if want(text.galley.text()) => {
                Some(Rect::from_min_size(text.pos, text.galley.size()).center())
            }
            Shape::Vec(shapes) => shapes.iter().find_map(|shape| walk(shape, want)),
            _ => None,
        }
    }
    output
        .shapes
        .iter()
        .find_map(|clipped| walk(&clipped.shape, &want))
}

fn everything() -> Query {
    Query {
        filter: String::new(),
        loopback: true,
        closed: true,
        listeners: true,
        sort: FlowSort::default(),
    }
}

#[test]
fn flows_rows_equal_the_replayed_history_and_ages_count_from_the_shown_time() {
    let mut win = Win::on(NetView::Flows, vec2(1360.0, 860.0));
    win.at(210);
    let shown = win.fake.ago(210);
    let net =
        NetCtx::new(&win.app.net.flows, win.app.snapshot.as_ref(), None).with_rewind(&win.app);
    assert_eq!(net.at, Some(shown));
    assert_eq!(net.view_now(), shown, "ages count from T, not from now");
    let set = build(&net, &everything());
    assert_eq!(set.rows.len(), win.app.net.flows.iter().count());
    let npm = set.rows.iter().filter(|r| r.host == "registry.npmjs.org");
    assert_eq!(npm.count(), 12, "npm's connections are open at -3:30");
    assert!(
        set.rows.iter().all(|row| row.first_seen <= shown),
        "no flow that began after T"
    );
}

#[test]
fn scrubbing_with_the_local_pause_on_still_changes_the_rows() {
    let mut win = Win::on(NetView::Flows, vec2(1360.0, 860.0));
    let ctx = egui::Context::default();
    let count = |win: &Win, paused: bool| {
        let mut n = 0;
        let _ = ctx.run(egui::RawInput::default(), |c| {
            egui::CentralPanel::default().show(c, |ui| {
                let net = NetCtx::new(&win.app.net.flows, win.app.snapshot.as_ref(), None)
                    .with_rewind(&win.app);
                let id = ui.id().with("rows");
                n = rows_for(ui, id, &net, &everything(), paused).rows.len();
            });
        });
        n
    };
    win.at(210);
    let with_npm = count(&win, true);
    win.at(270);
    let without_npm = count(&win, true);
    assert_eq!(
        with_npm - without_npm,
        12,
        "-4:30 is before npm opened its 12 connections, pause or not"
    );
    // The same view paused while live keeps what it had.
    crate::rewind::resume(&mut win.app);
    let kept = count(&win, true);
    assert_eq!(kept, count(&win, true));
}

#[test]
fn the_toolbar_button_pauses_and_resumes_the_timeline() {
    let mut win = Win::on(NetView::Flows, vec2(1360.0, 860.0));
    assert!(!win.app.rewind.is_rewound());
    let output = win.frame(Vec::new());
    let pause = find_text(&output, |text| text == "Pause").expect("the Pause button");
    win.click(pause);
    assert!(
        win.app.rewind.is_rewound(),
        "the button pauses the timeline"
    );
    let output = win.frame(Vec::new());
    let paused = |text: &str| text == "Paused" || text.contains("new flow");
    let button = find_text(&output, paused).expect("the Paused button");
    win.click(button);
    assert!(!win.app.rewind.is_rewound(), "pressing it again resumes");
}

#[test]
fn the_button_counts_flows_that_began_after_the_moment() {
    let mut win = Win::on(NetView::Flows, vec2(1360.0, 860.0));
    win.at(270);
    let net =
        NetCtx::new(&win.app.net.flows, win.app.snapshot.as_ref(), None).with_rewind(&win.app);
    let rewind = net.rewind.as_ref().expect("the timeline drives the screen");
    assert_eq!(rewind.new_flows, 12, "npm's connections came later");
    let text = win.text();
    assert!(text.contains("Paused \u{00b7} 12 new flows"), "{text}");
}

#[test]
fn a_flow_mark_is_absent_before_the_alert_first_seen() {
    let win = Win::on(NetView::Flows, vec2(1360.0, 860.0));
    let live = crate::rewind::live(&win.app);
    let record = live
        .flows
        .iter()
        .find(|r| r.host == "registry.npmjs.org")
        .expect("an npm flow");
    let (owner, remote) = (record.key.owner, record.key.remote);
    let fired = win.fake.ago(134);
    let mut alerts = demo::alerts(&[], &[]);
    let mut alert = alerts.swap_remove(0);
    alert.rule = crate::watch::by_id("net.beacon").expect("rule");
    alert.procs = vec![owner];
    alert.dest = None;
    alert.first_seen = fired;
    alert.last_seen = fired;
    alert.severity = crate::watch::Severity::Medium;
    alert.state = crate::watch::AlertState::New;
    let name = alert.actor.name.clone();
    let mut watch = crate::watch::Watch::live_for_tests();
    watch.inject_fake(vec![alert]);
    let before = WatchAt::new(&watch, Some(win.fake.ago(180)));
    let after = WatchAt::new(&watch, Some(win.fake.ago(60)));
    let live = WatchAt::new(&watch, None);
    assert!(before.mark_flow_to(owner, remote, None).is_none());
    assert!(before.flow_alert(owner, remote, None).is_none());
    assert!(before.mark_app(&name).is_none());
    assert!(before.alerts_for(WatchQuery::App(&name)).is_empty());
    for later in [after, live] {
        assert!(later.mark_flow_to(owner, remote, None).is_some());
        assert!(later.flow_alert(owner, remote, None).is_some());
        assert_eq!(later.alerts_for(WatchQuery::App(&name)).len(), 1);
    }
}

#[test]
fn a_selected_flow_that_did_not_exist_yet_is_a_ghost_with_a_banner() {
    let mut win = Win::on(NetView::Flows, vec2(1360.0, 860.0));
    let key = {
        let live = crate::rewind::live(&win.app);
        live.flows
            .iter()
            .find(|r| r.host == "registry.npmjs.org")
            .map(|r| r.key)
            .expect("an npm flow")
    };
    win.app.net.ui.selected = Some(key);
    win.at(270);
    let text = win.text();
    assert!(text.contains("not open at"), "{text}");
    assert!(text.contains("opened"), "{text}");
    assert!(
        win.app.net.ui.selected == Some(key),
        "the selection survives"
    );
    let (_, name, _) = super::rewind_ghost::flow(&win.app, key).expect("a ghost");
    assert!(name.contains("node.exe"), "{name}");
}

#[test]
fn flow_details_copy_ends_with_the_moment_when_rewound() {
    let mut win = Win::on(NetView::Flows, vec2(1360.0, 860.0));
    win.at(210);
    let net =
        NetCtx::new(&win.app.net.flows, win.app.snapshot.as_ref(), None).with_rewind(&win.app);
    let suffix = net.copy_suffix().expect("a suffix while rewound");
    assert!(suffix.starts_with("As of ") && suffix.ends_with("(SweepLoom timeline)"));
    crate::rewind::resume(&mut win.app);
    let net =
        NetCtx::new(&win.app.net.flows, win.app.snapshot.as_ref(), None).with_rewind(&win.app);
    assert!(net.copy_suffix().is_none());
}
