//! The Ports tab while the timeline shows a past moment.

use std::cell::Cell;
use std::collections::HashSet;

use eframe::egui::{self, vec2};
use sweeploom_core::ProcessKey;
use sweeploom_network::Firewall;

use super::actions::{Action, ElevatedActions, Target};
use super::detail::{Event, copy_text_at};
use super::row::{self, Row};
use super::screen_rows::stop_live;
use super::{PortsState, act, fixtures, ghost, inputs};
use crate::netview::ctx::NetCtx;
use crate::netview::rewind_net_tests::Win;
use crate::top_tabs::NetView;
use crate::widgets::fit;

fn win(size: (f32, f32)) -> Win {
    Win::on(NetView::Ports, vec2(size.0, size.1))
}

/// The rows the tab builds from the moment on screen.
fn rows_of(win: &Win) -> Vec<Row> {
    let net =
        NetCtx::new(&win.app.net.flows, win.app.snapshot.as_ref(), None).with_rewind(&win.app);
    let running = ghost::running(&win.app, &net);
    row::build(&inputs::live(&net, running.as_ref()), &Firewall::Loading)
}

fn has(rows: &[Row], port: u16) -> bool {
    rows.iter().any(|row| row.port() == port)
}

#[test]
fn ports_lists_5173_at_minus_4_and_not_at_minus_6() {
    let mut win = win((1360.0, 860.0));
    win.at(240);
    assert!(
        has(&rows_of(&win), 5173),
        "vite listened from -5:05 to -1:00"
    );
    win.at(360);
    assert!(!has(&rows_of(&win), 5173), "vite had not started at -6:00");
    crate::rewind::resume(&mut win.app);
    assert!(!has(&rows_of(&win), 5173), "and it is gone now");
}

/// An elevated helper that counts its calls.
struct Counting(Cell<u32>);

impl ElevatedActions for Counting {
    fn ready(&self) -> bool {
        true
    }
    fn block_port(&self, _: &Target) -> Result<String, String> {
        self.0.set(self.0.get() + 1);
        Ok("blocked".to_owned())
    }
    fn stop_service(&self, _: &str) -> Result<String, String> {
        self.0.set(self.0.get() + 1);
        Ok("stopped".to_owned())
    }
    fn disable_service(&self, _: &str) -> Result<String, String> {
        self.0.set(self.0.get() + 1);
        Ok("disabled".to_owned())
    }
}

fn demo_row() -> Row {
    let fake = fixtures::fake();
    row::build(&fake.inputs, &fake.firewall)
        .into_iter()
        .find(|row| row.port() == 5173)
        .expect("the demo node row")
}

#[test]
fn an_elevated_action_from_a_past_moment_never_calls_the_helper_and_resumes() {
    let row = demo_row();
    let helper = Counting(Cell::new(0));
    for action in [
        Action::BlockPort,
        Action::StopService,
        Action::DisableService,
    ] {
        let note = act::elevated_with(&helper, action, &row, false);
        assert_eq!(note, act::CHOOSE_AGAIN);
    }
    assert_eq!(helper.0.get(), 0, "no call while rewound");
    let done = act::elevated_with(&helper, Action::BlockPort, &row, true);
    assert_eq!((done.as_str(), helper.0.get()), ("blocked", 1));

    // Through the click handler: the note is set and the answer is Resume.
    let history = crate::netview::FlowHistory::default();
    let mut net = NetCtx::new(&history, None, None);
    net.at = Some(std::time::SystemTime::now());
    let ctx = egui::Context::default();
    let mut state = PortsState::default();
    let mut answer = None;
    let _ = ctx.run(egui::RawInput::default(), |c| {
        egui::CentralPanel::default().show(c, |ui| {
            let event = Event::Elevated(Action::BlockPort);
            answer = act::react(ui, &row, event, &mut state, &net);
        });
    });
    assert!(matches!(answer, Some(super::screen::Act::Resume)));
    assert_eq!(state.note.as_deref(), Some(act::CHOOSE_AGAIN));
}

#[test]
fn stop_from_a_past_row_goes_live_then_asks_for_the_live_row_or_says_it_is_closed() {
    let mut win = win((1360.0, 860.0));
    win.at(240);
    let rows = rows_of(&win);
    let vite = rows.iter().find(|r| r.port() == 5173).expect("vite").id;
    let steady = rows.iter().find(|r| r.port() == 135).expect("steady").id;

    let mut state = PortsState::default();
    stop_live(&mut win.app, &mut state, vite);
    assert!(!win.app.rewind.is_rewound(), "it went back to live first");
    assert!(state.stop.is_none());
    assert_eq!(state.note.as_deref(), Some("Port 5173 is not open now."));

    win.at(240);
    stop_live(&mut win.app, &mut state, steady);
    assert!(!win.app.rewind.is_rewound());
    assert_eq!(
        state.stop,
        Some(steady),
        "the confirmation opens for the live row"
    );
}

#[test]
fn stop_confirm_from_a_past_moment_stops_nothing() {
    let row = demo_row();
    let note = act::stop(&row, false, false);
    assert_eq!(note, act::BACK_TO_LIVE);
    let demo = act::stop(&row, true, true);
    assert!(demo.contains("Demo data"), "{demo}");
}

#[test]
fn a_past_row_whose_owner_is_not_live_shows_no_services() {
    let owner = ProcessKey::new(2260, Some(std::time::UNIX_EPOCH));
    let history = crate::netview::fixtures::history(&[(owner, "svchost.exe".to_owned())], false);
    let net = NetCtx::new(&history, None, None);
    crate::netview::service_names::FAKE.with(|fake| {
        fake.borrow_mut().insert(2260, vec!["Dnscache".to_owned()]);
    });
    let live = inputs::live(&net, None);
    assert!(
        live.iter().any(|input| !input.services.is_empty()),
        "live: hosted"
    );
    let none: HashSet<ProcessKey> = HashSet::new();
    let past = inputs::live(&net, Some(&none));
    assert!(!past.is_empty() && past.iter().all(|input| input.services.is_empty()));
    let running: HashSet<ProcessKey> = [owner].into_iter().collect();
    let same = inputs::live(&net, Some(&running));
    assert!(
        same.iter().any(|input| !input.services.is_empty()),
        "a live owner keeps them"
    );
}

#[test]
fn a_selected_port_that_was_not_open_is_a_ghost_that_names_it() {
    let mut win = win((1360.0, 860.0));
    win.at(240);
    let ctx = win.ctx.clone();
    crate::netview::ports_select_for_shot(&mut win.app, &ctx, 5173);
    assert!(win.app.net.ports.selected.is_some());
    win.at(360);
    let text = win.text();
    assert!(text.contains("port 5173"), "{text}");
    assert!(text.contains("not listening at"), "{text}");
    assert!(text.contains("opened"), "{text}");
    assert!(
        win.app.net.ports.selected.is_some(),
        "the selection survives"
    );
}

#[test]
fn a_port_selected_at_a_moment_that_has_it_shows_its_details_not_a_ghost() {
    let mut win = win((1360.0, 860.0));
    let at = win.fake.ago(240);
    crate::rewind::seek(&mut win.app, at);
    crate::rewind::frame(&mut win.app, &win.ctx);
    let ctx = win.ctx.clone();
    crate::netview::ports_select_for_shot(&mut win.app, &ctx, 5173);
    let text = win.text();
    assert!(text.contains("Why this verdict"), "{text}");
    assert!(!text.contains("not listening at"), "{text}");
}

#[test]
fn copy_ends_with_the_moment_only_when_rewound() {
    let row = demo_row();
    let live = copy_text_at(&row, None);
    assert_eq!(live, "tcp 0.0.0.0:5173 (node.exe, pid 4242)");
    let past = copy_text_at(&row, Some("As of 14:03:12 (SweepLoom timeline)"));
    assert_eq!(
        past,
        "tcp 0.0.0.0:5173 (node.exe, pid 4242)\nAs of 14:03:12 (SweepLoom timeline)"
    );
}

#[test]
fn the_details_fit_without_a_page_scroll_at_880x600_and_the_default_size() {
    let mut failures = Vec::new();
    for size in [
        (880.0, 600.0),
        (1020.0, 712.0),
        (1160.0, 600.0),
        (1360.0, 860.0),
        (1700.0, 900.0),
    ] {
        for port in [3389_u16, 5173, 445] {
            for rewound in [false, true] {
                let mut win = win(size);
                win.app.net.ports.inject_fake(fixtures::fake());
                win.app.net.ports.select_port(port);
                if rewound {
                    win.at(240);
                }
                win.text();
                let fit = fit::last(&win.ctx).unwrap_or_default();
                if fit.fallback || fit.overflow > 1.0 {
                    failures.push(format!(
                        "{size:?} port {port} rewound {rewound}: overflow {:.1}, fallback {}",
                        fit.overflow, fit.fallback
                    ));
                }
                if !fit.trailing || fit.trailing_height < fit::TABLE_MIN + fit::TABLE_HEAD {
                    failures.push(format!("{size:?} port {port}: trailing {fit:?}"));
                }
            }
        }
    }
    assert!(failures.is_empty(), "{}", failures.join("\n"));
}
