//! The Alerts tab while the timeline shows a past moment, and the detail pane's
//! layout: the buttons never overlap the body.

use std::time::SystemTime;

use eframe::egui::{self, Pos2, Rect, Shape, vec2};
use sweeploom_rewind::{FakeShape, FakeTimeline};

use super::{Alert, WatchView, demo, demo_agents};
use crate::app::SweepLoomApp;
use crate::nav::Nav;
use crate::widgets::fit;

/// The fixture alerts with the encoded-command one fired at -2:14.
fn alerts(fake: &FakeTimeline) -> Vec<Alert> {
    let mut all = demo::alerts(&[], &[]);
    all.extend(demo_agents::alerts(None));
    for alert in &mut all {
        if alert
            .card
            .as_ref()
            .is_some_and(|card| card.decoded.is_some())
        {
            alert.first_seen = fake.ago(134);
            alert.last_seen = alert.first_seen;
            alert.title = LATE.to_owned();
        } else {
            alert.first_seen = fake.ago(900);
        }
    }
    all
}

/// An app on the Alerts tab with the made-up timeline and its alerts.
struct Win {
    ctx: egui::Context,
    app: SweepLoomApp,
    fake: FakeTimeline,
    size: egui::Vec2,
    time: f64,
}

impl Win {
    fn new(width: f32, height: f32) -> Self {
        let mut app = crate::app::for_layout_tests();
        let shape = FakeShape {
            procs: 24,
            flows: 10,
            ..FakeShape::default()
        };
        let fake = FakeTimeline::demo(SystemTime::now(), shape);
        crate::rewind::inject_fake(&mut app, &fake);
        app.watch.inject_fake(alerts(&fake));
        app.nav = Nav::Watch;
        app.watch.set_view(WatchView::Alerts);
        // Agent activity is listed, not folded into a group.
        app.prefs.watch_agents = crate::prefs::AgentMode::Show;
        let mut win = Self {
            ctx: egui::Context::default(),
            app,
            fake,
            size: vec2(width, height),
            time: 0.0,
        };
        win.settle();
        win
    }

    fn frame(&mut self) -> egui::FullOutput {
        self.time += 0.1;
        crate::rewind::frame(&mut self.app, &self.ctx);
        let input = egui::RawInput {
            screen_rect: Some(Rect::from_min_size(Pos2::ZERO, self.size)),
            time: Some(self.time),
            ..egui::RawInput::default()
        };
        let app = &mut self.app;
        self.ctx.run(input, |ctx| crate::chrome::draw(ctx, app))
    }

    fn settle(&mut self) {
        for _ in 0..3 {
            self.frame();
        }
    }

    fn at(&mut self, secs: u64) {
        let at = self.fake.ago(secs);
        crate::rewind::seek(&mut self.app, at);
        self.settle();
    }

    fn text(&mut self) -> String {
        self.settle();
        let output = self.frame();
        let mut out = String::new();
        fn walk(shape: &Shape, out: &mut String) {
            match shape {
                Shape::Text(text) => {
                    out.push_str(text.galley.text());
                    out.push('\n');
                }
                Shape::Vec(shapes) => shapes.iter().for_each(|shape| walk(shape, out)),
                _ => {}
            }
        }
        output.shapes.iter().for_each(|c| walk(&c.shape, &mut out));
        out
    }

    fn select_decoded(&mut self) {
        let id = (self.app.watch.alerts().iter())
            .find(|alert| alert.card.as_ref().is_some_and(|c| c.decoded.is_some()))
            .map(|alert| alert.id)
            .expect("the decoded alert");
        self.app.watch.select(id);
    }
}

/// A title no other fixture has.
const LATE: &str = "Encoded command that fired at minus 2:14";

#[test]
fn the_list_hides_an_alert_that_fired_after_t_and_says_how_many() {
    let mut win = Win::new(1360.0, 860.0);
    let live = win.text();
    assert!(live.contains(LATE), "live shows it");
    assert!(!live.contains("newer alert"), "{live}");
    win.at(180);
    let past = win.text();
    assert!(!past.contains(LATE), "the alert came at -2:14, after -3:00");
    assert!(past.contains("1 newer alert"), "{past}");
    assert!(past.contains("Back to live"), "{past}");
    assert!(past.contains("so far"), "{past}");
    win.at(100);
    let after = win.text();
    assert!(after.contains(LATE), "at -1:40 it has fired");
    assert!(after.contains("No newer alerts"), "{after}");
}

#[test]
fn the_detail_of_a_late_alert_says_when_it_fired_and_offers_a_jump() {
    let mut win = Win::new(1360.0, 860.0);
    win.select_decoded();
    win.at(180);
    let text = win.text();
    assert!(text.contains("after the moment shown"), "{text}");
    assert!(text.contains("Fired at"), "{text}");
    assert!(text.contains("Jump"), "{text}");
    assert!(
        !text.contains("Process at the time"),
        "no facts from the future"
    );
}

#[test]
fn ages_in_the_list_count_from_the_shown_time() {
    let win = Win::new(1360.0, 860.0);
    let old = (win.app.watch.alerts().iter())
        .find(|alert| alert.first_seen == win.fake.ago(900))
        .expect("an old alert");
    // The alert was last seen 15 minutes before the newest frame, which is
    // 12 minutes before -3:00.
    let at_t = super::ui_parts::age(win.fake.ago(180), old.first_seen);
    assert_eq!(at_t, "12m");
    assert_eq!(super::ui_parts::age(win.fake.ago(0), old.first_seen), "15m");
}

#[test]
fn the_buttons_row_never_overlaps_the_body_at_either_size() {
    for (width, height) in [(880.0, 600.0), (1360.0, 860.0), (1100.0, 700.0)] {
        for rewound in [false, true] {
            let mut win = Win::new(width, height);
            win.select_decoded();
            if rewound {
                win.at(60);
            }
            win.settle();
            let id = egui::Id::new("watch-detail-rects");
            let found = win.ctx.data(|d| d.get_temp::<((f32, f32, f32), f32)>(id));
            let (rects, panel_bottom) = found.expect("the detail was drawn");
            let (body_bottom, buttons_top, buttons_bottom) = rects;
            let at = format!("{width}x{height} rewound {rewound}: {rects:?} panel {panel_bottom}");
            assert!(
                buttons_top >= body_bottom + 4.0,
                "buttons overlap the body: {at}"
            );
            assert!(
                buttons_bottom <= panel_bottom + 0.5,
                "buttons leave the card: {at}"
            );
            let fit = fit::last(&win.ctx).unwrap_or_default();
            assert!(!fit.fallback && fit.overflow <= 1.0, "{at}: {fit:?}");
        }
    }
}
