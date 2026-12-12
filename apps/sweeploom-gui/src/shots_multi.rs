//! Inspector shots of multi-process sessions: members, roles, tabs and windows.
//! They need `SWEEPLOOM_SHOTS_FAKE=inspector`.

use eframe::egui;
use sweeploom_core::SessionId;
use sweeploom_tabs::Titles;

use super::sessions::{CLAUDE, CODE, EDGE};
use super::titles;
use super::{ShotSpec, TourPicks, shot, sized};
use crate::app::SweepLoomApp;
use crate::inspect::{InspectTab, Subject};
use crate::nav::Nav;

/// Part numbers of the session switch: Members, Activity, Details, Tabs.
const MEMBERS: usize = 0;
const TABS: usize = 3;

fn open(
    (app, ctx, picks): (&mut SweepLoomApp, &egui::Context, &mut TourPicks),
    id: SessionId,
    part: usize,
    titles: Option<Titles>,
) {
    if !picks.fake.inspector {
        eprintln!("shots: needs SWEEPLOOM_SHOTS_FAKE=inspector; skipping");
        picks.skip = true;
        return;
    }
    ctx.data_mut(|data| data.insert_temp(egui::Id::new("session-part"), part));
    if let Some(titles) = titles {
        app.inspect.titles.pin(titles);
    }
    app.inspect
        .open(Subject::Session(id), InspectTab::Overview, None);
}

fn browser_members(app: &mut SweepLoomApp, ctx: &egui::Context, picks: &mut TourPicks) {
    open(
        (app, ctx, picks),
        EDGE,
        MEMBERS,
        Some(titles::edge_titles()),
    );
}

fn browser_tabs(app: &mut SweepLoomApp, ctx: &egui::Context, picks: &mut TourPicks) {
    open((app, ctx, picks), EDGE, TABS, Some(titles::edge_titles()));
}

fn browser_timeout(app: &mut SweepLoomApp, ctx: &egui::Context, picks: &mut TourPicks) {
    open(
        (app, ctx, picks),
        EDGE,
        TABS,
        Some(titles::timed_out_titles()),
    );
}

fn claude_members(app: &mut SweepLoomApp, ctx: &egui::Context, picks: &mut TourPicks) {
    open((app, ctx, picks), CLAUDE, MEMBERS, None);
}

fn claude_windows(app: &mut SweepLoomApp, ctx: &egui::Context, picks: &mut TourPicks) {
    let titles = titles::app_titles("Claude");
    open((app, ctx, picks), CLAUDE, TABS, Some(titles));
}

fn code_members(app: &mut SweepLoomApp, ctx: &egui::Context, picks: &mut TourPicks) {
    open((app, ctx, picks), CODE, MEMBERS, None);
}

/// Shots of the made-up sessions, in tour order.
pub(super) fn shots() -> Vec<ShotSpec> {
    let n = Nav::Overview;
    vec![
        shot(
            "inspect-session-browser-members",
            n,
            browser_members,
            4,
            false,
        ),
        shot("inspect-session-browser-tabs", n, browser_tabs, 4, false),
        shot(
            "inspect-session-claude-members",
            n,
            claude_members,
            4,
            false,
        ),
        shot(
            "inspect-session-claude-windows",
            n,
            claude_windows,
            4,
            false,
        ),
        shot("inspect-session-vscode-members", n, code_members, 4, false),
        shot(
            "inspect-session-browser-timeout",
            n,
            browser_timeout,
            4,
            false,
        ),
        sized(
            shot(
                "inspect-session-browser-timeout-880",
                n,
                browser_timeout,
                4,
                false,
            ),
            880.0,
            600.0,
        ),
        sized(
            shot(
                "inspect-session-browser-members-880",
                n,
                browser_members,
                4,
                false,
            ),
            880.0,
            600.0,
        ),
        sized(
            shot(
                "inspect-session-browser-tabs-880",
                n,
                browser_tabs,
                4,
                false,
            ),
            880.0,
            600.0,
        ),
    ]
}
