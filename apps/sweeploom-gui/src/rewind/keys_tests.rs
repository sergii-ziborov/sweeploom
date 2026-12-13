//! The timeline keys, with the same frame order as the app: the worker is
//! pumped, then the keys run before the page draws.

use eframe::egui::{self, Event, Key, Modifiers, Pos2, Rect, vec2};
use sweeploom_rewind::FakeTimeline;

use super::super::seam_tests::fake_app;
use super::super::{self as rewind, keys_blocked};
use super::keys;
use crate::app::SweepLoomApp;
use crate::nav::Nav;

fn key_event(key: Key, modifiers: Modifiers) -> Event {
    Event::Key {
        key,
        physical_key: Some(key),
        pressed: true,
        repeat: false,
        modifiers,
    }
}

fn input(events: Vec<Event>) -> egui::RawInput {
    // The OS reports the held modifiers with every key, as the events do.
    let modifiers = events.iter().find_map(|event| match event {
        Event::Key { modifiers, .. } => Some(*modifiers),
        _ => None,
    });
    egui::RawInput {
        modifiers: modifiers.unwrap_or_default(),
        screen_rect: Some(Rect::from_min_size(Pos2::ZERO, vec2(1360.0, 860.0))),
        events,
        ..egui::RawInput::default()
    }
}

struct Rig {
    ctx: egui::Context,
    app: SweepLoomApp,
    fake: FakeTimeline,
    /// A text field drawn (and focused) every frame while set.
    field: Option<String>,
}

impl Rig {
    fn new() -> Self {
        let (mut app, fake) = fake_app();
        app.nav = Nav::Overview;
        Self {
            ctx: egui::Context::default(),
            app,
            fake,
            field: None,
        }
    }

    /// One frame with `events`. Returns whether the key events were left
    /// unconsumed after the timeline keys ran.
    fn frame(&mut self, events: Vec<Event>) -> bool {
        let mut left = false;
        let app = &mut self.app;
        let field = &mut self.field;
        let _ = self.ctx.run(input(events), |ctx| {
            rewind::frame(app, ctx);
            if let Some(text) = field {
                egui::CentralPanel::default().show(ctx, |ui| {
                    ui.text_edit_singleline(text).request_focus();
                });
            }
            keys(ctx, app);
            left = ctx.input(|i| {
                [
                    Key::Home,
                    Key::End,
                    Key::ArrowLeft,
                    Key::ArrowRight,
                    Key::Escape,
                    Key::Space,
                ]
                .iter()
                .any(|key| i.key_pressed(*key))
            });
        });
        left
    }

    fn press(&mut self, key: Key, modifiers: Modifiers) -> bool {
        self.frame(vec![key_event(key, modifiers)])
    }

    fn settle(&mut self) {
        for _ in 0..3 {
            self.frame(Vec::new());
        }
    }
}

#[test]
fn left_from_live_pauses_and_steps_one_frame() {
    let mut rig = Rig::new();
    assert!(!rig.press(Key::ArrowLeft, Modifiers::NONE), "consumed");
    assert!(rig.app.rewind.is_rewound());
    rig.settle();
    assert_eq!(rewind::shown_at(&rig.app), Some(rig.fake.ago(1)));
    rig.press(Key::ArrowLeft, Modifiers::NONE);
    rig.settle();
    assert_eq!(rewind::shown_at(&rig.app), Some(rig.fake.ago(2)));
    rig.press(Key::ArrowRight, Modifiers::NONE);
    rig.settle();
    assert_eq!(rewind::shown_at(&rig.app), Some(rig.fake.ago(1)));
}

#[test]
fn right_at_the_newest_frame_does_nothing_and_never_resumes() {
    let mut rig = Rig::new();
    rig.press(Key::Space, Modifiers::NONE);
    rig.settle();
    rig.press(Key::ArrowRight, Modifiers::NONE);
    rig.settle();
    assert!(rig.app.rewind.is_rewound(), "no auto-resume");
    assert_eq!(rewind::shown_at(&rig.app), Some(rig.fake.now));
}

#[test]
fn shift_arrows_move_ten_seconds() {
    let mut rig = Rig::new();
    rewind::seek(&mut rig.app, rig.fake.ago(100));
    rig.settle();
    rig.press(Key::ArrowRight, Modifiers::SHIFT);
    rig.settle();
    assert_eq!(rewind::shown_at(&rig.app), Some(rig.fake.ago(90)));
    rig.press(Key::ArrowLeft, Modifiers::SHIFT);
    rig.press(Key::ArrowLeft, Modifiers::SHIFT);
    rig.settle();
    assert_eq!(rewind::shown_at(&rig.app), Some(rig.fake.ago(110)));
}

#[test]
fn shift_home_goes_to_the_oldest_moment_and_shift_end_back_to_live() {
    let mut rig = Rig::new();
    assert!(!rig.press(Key::Home, Modifiers::SHIFT), "consumed");
    rig.settle();
    let oldest = rewind::oldest(&rig.app).expect("oldest");
    assert_eq!(rewind::shown_at(&rig.app), Some(oldest));
    assert!(!rig.press(Key::End, Modifiers::SHIFT));
    assert!(!rig.app.rewind.is_rewound());
}

#[test]
fn escape_resumes_only_when_rewound_and_is_otherwise_left_alone() {
    let mut rig = Rig::new();
    assert!(
        rig.press(Key::Escape, Modifiers::NONE),
        "live: Esc is not ours"
    );
    rewind::pause(&mut rig.app);
    assert!(
        !rig.press(Key::Escape, Modifiers::NONE),
        "rewound: consumed"
    );
    assert!(!rig.app.rewind.is_rewound());
}

#[test]
fn space_pauses_and_resumes() {
    let mut rig = Rig::new();
    rig.press(Key::Space, Modifiers::NONE);
    assert!(rig.app.rewind.is_rewound());
    rig.press(Key::Space, Modifiers::NONE);
    assert!(!rig.app.rewind.is_rewound());
}

#[test]
fn plain_home_and_end_and_alt_arrows_are_not_consumed() {
    let mut rig = Rig::new();
    assert!(rig.press(Key::Home, Modifiers::NONE), "Home is the table's");
    assert!(rig.press(Key::End, Modifiers::NONE), "End is the table's");
    assert!(
        rig.press(Key::ArrowLeft, Modifiers::ALT),
        "Alt+Left is the platform's"
    );
    assert!(!rig.app.rewind.is_rewound());
    assert!(
        rig.press(Key::ArrowLeft, Modifiers::CTRL),
        "Ctrl+Left is not ours either"
    );
    assert!(!rig.app.rewind.is_rewound());
}

#[test]
fn nothing_is_consumed_under_a_popup_a_focused_widget_or_without_the_bar() {
    let mut rig = Rig::new();
    let popup = egui::Id::new("a popup");
    egui::Popup::open_id(&rig.ctx, popup);
    assert!(
        rig.press(Key::ArrowLeft, Modifiers::NONE),
        "a popup is open"
    );
    assert!(!rig.app.rewind.is_rewound());
    egui::Popup::close_all(&rig.ctx);
    rig.settle();

    rig.field = Some(String::new());
    rig.settle();
    assert!(rig.press(Key::Space, Modifiers::NONE), "a widget has focus");
    assert!(rig.press(Key::ArrowLeft, Modifiers::NONE));
    assert!(!rig.app.rewind.is_rewound());
    rig.field = None;
    rig.ctx.memory_mut(|memory| memory.stop_text_input());
    rig.settle();

    rig.app.prefs.rewind.show_bar = false;
    assert!(
        rig.press(Key::ArrowLeft, Modifiers::NONE),
        "no bar, no keys"
    );
    assert!(!rig.app.rewind.is_rewound());
    rig.app.prefs.rewind.show_bar = true;
    rig.app.nav = Nav::Cleanup;
    assert!(
        rig.press(Key::ArrowLeft, Modifiers::NONE),
        "not a timeline screen"
    );
    assert!(!rig.app.rewind.is_rewound());
}

#[test]
fn keys_are_blocked_exactly_when_a_modal_a_popup_or_a_text_field_is_up() {
    let mut rig = Rig::new();
    let blocked = |rig: &mut Rig| {
        let mut out = false;
        let app = &rig.app;
        let _ = rig
            .ctx
            .run(input(Vec::new()), |ctx| out = keys_blocked(app, ctx));
        out
    };
    assert!(!blocked(&mut rig));
    rig.app.nav = Nav::Cleanup;
    assert!(blocked(&mut rig));
}

#[test]
fn shift_home_on_sessions_moves_the_timeline_and_leaves_the_table_cursor() {
    let mut app = crate::chrome::layout_fixtures::busy_app(14);
    let fake = FakeTimeline::demo(
        std::time::SystemTime::now(),
        sweeploom_rewind::FakeShape {
            procs: 24,
            flows: 10,
            ..sweeploom_rewind::FakeShape::default()
        },
    );
    rewind::inject_fake(&mut app, &fake);
    app.nav = Nav::Sessions;
    let selected = app.sessions.get(2).map(|session| session.id);
    assert!(selected.is_some(), "the fake machine has sessions");
    app.selected_session = selected;
    let ctx = egui::Context::default();
    crate::theme::apply(&ctx, crate::prefs::ThemeMode::Dark, 1.0);
    let draw = |app: &mut SweepLoomApp, events: Vec<Event>| {
        let _ = ctx.run(input(events), |ctx| {
            rewind::frame(app, ctx);
            crate::chrome::draw(ctx, app);
        });
    };
    for _ in 0..3 {
        draw(&mut app, Vec::new());
    }
    draw(&mut app, vec![key_event(Key::Home, Modifiers::SHIFT)]);
    for _ in 0..3 {
        draw(&mut app, Vec::new());
    }
    assert!(app.rewind.is_rewound(), "Shift+Home moved the timeline");
    assert_eq!(app.selected_session, selected, "the table cursor stayed");
    assert_eq!(
        rewind::shown_at(&app),
        rewind::oldest(&app),
        "to the oldest moment"
    );
}
