//! The bar in an egui harness: clicks, drags, the buttons, the window chip and
//! the hover card. Frames run the way the app runs them: the worker is pumped
//! first, then the bar draws.

use std::time::{Duration, SystemTime};

use eframe::egui::{self, Event, Modifiers, PointerButton, Pos2, Rect, vec2};
use sweeploom_rewind::FakeTimeline;

use super::buttons::window_menu;
use super::cache::data;
use super::hover::{Facts, card};
use super::lay::{Layout, for_bar};
use crate::app::SweepLoomApp;
use crate::prefs_rewind::RewindWindow;
use crate::rewind::seam_tests::fake_app;
use crate::rewind::{self, BAR_H};

pub(super) struct Rig {
    pub ctx: egui::Context,
    pub app: SweepLoomApp,
    pub fake: FakeTimeline,
    pub width: f32,
}

impl Rig {
    pub fn new(width: f32) -> Self {
        let (app, fake) = fake_app();
        let ctx = egui::Context::default();
        crate::theme::apply(&ctx, crate::prefs::ThemeMode::Dark, 1.0);
        let mut rig = Self {
            ctx,
            app,
            fake,
            width,
        };
        rig.frame(Vec::new());
        rig
    }

    /// One frame with `events`: pump the worker, draw the bar at the origin.
    pub fn frame(&mut self, events: Vec<Event>) {
        let input = egui::RawInput {
            screen_rect: Some(Rect::from_min_size(
                Pos2::ZERO,
                vec2(self.width + 260.0, 200.0),
            )),
            events,
            ..egui::RawInput::default()
        };
        let app = &mut self.app;
        let width = self.width;
        let _ = self.ctx.run(input, |ctx| {
            rewind::frame(app, ctx);
            egui::CentralPanel::default()
                .frame(egui::Frame::NONE)
                .show(ctx, |ui| {
                    let rect = Rect::from_min_size(Pos2::ZERO, vec2(width, BAR_H));
                    rewind::bar(
                        &mut ui.new_child(egui::UiBuilder::new().max_rect(rect)),
                        app,
                    );
                });
        });
    }

    /// Where the parts sit now.
    pub fn layout(&mut self) -> Layout {
        let mut out = None;
        let (width, app) = (self.width, &self.app);
        let _ = self.ctx.run(
            egui::RawInput {
                screen_rect: Some(Rect::from_min_size(Pos2::ZERO, vec2(width + 260.0, 200.0))),
                ..egui::RawInput::default()
            },
            |ctx| {
                egui::CentralPanel::default().show(ctx, |ui| {
                    let rect = Rect::from_min_size(Pos2::ZERO, vec2(width, BAR_H));
                    let child = ui.new_child(egui::UiBuilder::new().max_rect(rect));
                    out = Some(for_bar(&child, app).0);
                });
            },
        );
        out.expect("layout")
    }
    /// The x of a fraction along the window, inside the track.
    pub fn x_at(&mut self, frac: f32) -> f32 {
        let inner = self.layout().track.shrink(1.0);
        inner.left() + frac * inner.width()
    }

    pub fn y(&mut self) -> f32 {
        self.layout().track.center().y
    }

    /// The point at a fraction along the window, in the middle of the track.
    pub fn pos(&mut self, frac: f32) -> Pos2 {
        Pos2::new(self.x_at(frac), self.y())
    }

    /// Two pixels from the track's right end.
    pub fn edge(&mut self) -> Pos2 {
        let inner = self.layout().track.shrink(1.0);
        Pos2::new(inner.right() - 2.0, inner.center().y)
    }

    pub fn move_to(&mut self, at: Pos2) {
        self.frame(vec![Event::PointerMoved(at)]);
    }
    pub fn press(&mut self, at: Pos2) {
        self.frame(vec![Event::PointerMoved(at)]);
        self.frame(vec![button(at, true)]);
    }

    pub fn release(&mut self, at: Pos2) {
        self.frame(vec![button(at, false)]);
    }

    pub fn click(&mut self, at: Pos2) {
        self.press(at);
        self.release(at);
    }

    /// Let the worker answer.
    pub fn settle(&mut self) {
        for _ in 0..3 {
            self.frame(Vec::new());
        }
    }

    pub fn bins(&mut self) -> super::binning::Bins {
        let inner = (self.layout().track.width() - 2.0) as usize;
        data(&self.ctx, &self.app, inner)
            .expect("data")
            .bins
            .clone()
    }
}

fn button(at: Pos2, pressed: bool) -> Event {
    Event::PointerButton {
        pos: at,
        button: PointerButton::Primary,
        pressed,
        modifiers: Modifiers::NONE,
    }
}

#[test]
fn a_click_on_the_track_seeks_to_the_time_at_that_x() {
    let mut rig = Rig::new(620.0);
    assert!(!rig.app.rewind.is_rewound());
    let at = rig.pos(0.5);
    let want = rig.bins().ms_at(0.5);
    rig.click(at);
    assert!(rig.app.rewind.is_rewound(), "a click leaves Live");
    let cursor = rewind::cursor_ms(&rig.app).expect("cursor");
    assert!(
        cursor.abs_diff(want) < 1500,
        "{cursor} vs {want}: within a pixel of time"
    );
    rig.settle();
    let shown = sweeploom_rewind::unix_ms(rewind::shown_at(&rig.app).expect("shown"));
    assert!(
        shown <= cursor && cursor - shown <= 5_000,
        "the newest frame at or before it"
    );
}

#[test]
fn a_drag_sends_at_most_one_request_per_frame_and_none_while_still() {
    let mut rig = Rig::new(620.0);
    let start = rig.pos(0.9);
    rig.press(start);
    let mut seqs = Vec::new();
    for frac in [0.8, 0.8, 0.7, 0.7, 0.6, 0.5] {
        let at = rig.pos(frac);
        rig.move_to(at);
        seqs.push(rig.app.rewind.seq);
    }
    assert!(rig.app.rewind.is_rewound());
    // The first request also leaves Live (two bumps); every later frame asks at most once.
    let begun = seqs
        .iter()
        .position(|seq| *seq > 0)
        .expect("the drag began");
    let steps: Vec<u64> = seqs[begun..]
        .windows(2)
        .map(|pair| pair[1] - pair[0])
        .collect();
    assert!(steps.iter().all(|step| *step <= 1), "{seqs:?}");
    assert_eq!(
        seqs[3], seqs[2],
        "a pointer held at the same x asks for nothing new"
    );
    assert!(steps.contains(&1), "{seqs:?}");
}

#[test]
fn releasing_near_the_live_head_goes_back_to_live() {
    let mut rig = Rig::new(620.0);
    let start = rig.pos(0.5);
    rig.press(start);
    let there = rig.pos(0.4);
    rig.move_to(there);
    rig.move_to(there);
    assert!(rig.app.rewind.is_rewound());
    let edge = rig.edge();
    rig.move_to(edge);
    rig.release(edge);
    assert!(!rig.app.rewind.is_rewound(), "dropped at the right edge");

    let start = rig.pos(0.5);
    rig.press(start);
    let middle = rig.pos(0.3);
    rig.move_to(middle);
    rig.move_to(middle);
    rig.release(middle);
    assert!(
        rig.app.rewind.is_rewound(),
        "dropped in the middle stays paused"
    );
}
#[test]
fn the_buttons_pause_step_and_go_back_to_live() {
    let mut rig = Rig::new(620.0);
    let lay = rig.layout();
    rig.click(lay.left[1].center());
    assert!(rig.app.rewind.is_rewound(), "Pause leaves Live");
    rig.click(lay.left[0].center());
    rig.settle();
    let shown = rewind::shown_at(&rig.app).expect("shown");
    assert!(shown < rig.fake.now, "step back moved one frame");
    let lay = rig.layout();
    rig.click(lay.left[2].center());
    rig.settle();
    assert_eq!(rewind::shown_at(&rig.app), Some(rig.fake.now));
    let lay = rig.layout();
    let live = lay.live.expect("Back to live shows while rewound");
    rig.click(live.center());
    assert!(!rig.app.rewind.is_rewound());
    let lay = rig.layout();
    rig.click(lay.left[2].center());
    assert!(
        !rig.app.rewind.is_rewound(),
        "step forward is off while live"
    );
}

#[test]
fn the_play_glyph_resumes_too() {
    let mut rig = Rig::new(620.0);
    rewind::pause(&mut rig.app);
    rig.settle();
    let lay = rig.layout();
    rig.click(lay.left[1].center());
    assert!(!rig.app.rewind.is_rewound());
}

#[test]
fn the_window_chip_lists_the_choices_and_a_pick_is_saved() {
    let mut rig = Rig::new(620.0);
    let mut rects = Vec::new();
    let input = |events| egui::RawInput {
        screen_rect: Some(Rect::from_min_size(Pos2::ZERO, vec2(400.0, 300.0))),
        events,
        ..egui::RawInput::default()
    };
    let app = &mut rig.app;
    let _ = rig.ctx.run(input(Vec::new()), |ctx| {
        egui::CentralPanel::default().show(ctx, |ui| rects = window_menu(ui, app));
    });
    let labels: Vec<_> = rects.iter().map(|(window, _)| window.label()).collect();
    assert_eq!(labels, ["1 min", "5 min", "10 min", "30 min"]);
    let target = rects[1].1.center();
    for events in [
        vec![Event::PointerMoved(target)],
        vec![button(target, true)],
        vec![button(target, false)],
    ] {
        let _ = rig.ctx.run(input(events), |ctx| {
            egui::CentralPanel::default().show(ctx, |ui| {
                window_menu(ui, &mut rig.app);
            });
        });
    }
    assert_eq!(rig.app.prefs.rewind.window, RewindWindow::Min5);
}

#[path = "bar_interaction_tests.rs"]
mod interaction;
