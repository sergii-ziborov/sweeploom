//! Settings > Appearance > Timeline (package R2). Edits `prefs.rewind`; the
//! timeline applies the change on its next frame.
//!
//! Appearance and Power leave very different heights to this card: 180 px at
//! the smallest window, 127 px just above the Compact threshold, over 500 on a
//! tall one. The card picks the richest layout that fits what is left, so the
//! page never scrolls (see `settings_timeline_ctl.rs`).

use std::time::Duration;

use eframe::egui;

use super::{marks, pane as card};
use crate::app::SweepLoomApp;
use crate::format::format_bytes;
use crate::prefs_rewind::TrayMode;
use crate::widgets::fit::Tier;

#[path = "settings_timeline_ctl.rs"]
mod ctl;

#[cfg(test)]
#[path = "settings_timeline_tests.rs"]
mod tests;

/// Height the five-row form needs, with its icon header and a hint line.
const FULL_NEEDS: f32 = 300.0;
/// Height the two-up form needs, with a plain title.
const COMPACT_NEEDS: f32 = 172.0;

/// How much of the card fits.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
enum Form {
    Full,
    Compact,
    Mini,
}

/// The richest form for `left` px of page.
fn form(left: f32) -> Form {
    if left >= FULL_NEEDS {
        Form::Full
    } else if left >= COMPACT_NEEDS {
        Form::Compact
    } else {
        Form::Mini
    }
}

/// The history lives in memory. Windows also reports session locks.
fn hint(tray: TrayMode) -> String {
    let mut text =
        "Kept in memory only, never written to disk. Cleared when the machine sleeps".to_owned();
    if cfg!(windows) {
        text.push_str(" or locks");
    }
    text.push_str(" and when SweepLoom quits");
    if tray == TrayMode::Clear {
        text.push_str(", and when the window hides to the tray");
    }
    text.push_str(". Records only the samples SweepLoom already takes");
    if tray == TrayMode::Keep {
        text.push_str(", plus one every 30 s while the window is in the tray");
    }
    text.push('.');
    text
}

/// `10 min kept`, or seconds while the timeline is young.
fn kept(span: Duration) -> String {
    let secs = span.as_secs();
    if secs < 60 {
        format!("{secs} s kept")
    } else {
        format!("{} min kept", (secs + 30) / 60)
    }
}

/// `Using 2.0 MB · 10 min kept`: what the smaller forms have room for.
fn short(app: &SweepLoomApp) -> String {
    match app.timeline_usage() {
        Some(usage) => format!(
            "Using {} \u{b7} {}",
            format_bytes(usage.bytes as u64),
            kept(usage.kept)
        ),
        None if app.prefs.rewind.enabled => "Nothing recorded yet.".to_owned(),
        None => "Off".to_owned(),
    }
}

/// `Using 2.0 MB · 10 min kept · detail 3 s (Power: Balanced)`, plus the
/// memory that exists only while paused.
fn summary(app: &SweepLoomApp) -> String {
    let Some(usage) = app.timeline_usage() else {
        return "Nothing recorded yet.".to_owned();
    };
    let power = app.prefs.power;
    let mut text = format!(
        "{} \u{b7} detail {} s (Power: {})",
        short(app),
        power.sample_interval().as_secs(),
        power.label()
    );
    if app.rewind.is_rewound() && usage.transient > 0 {
        text.push_str(&format!(
            " \u{b7} +{} while paused",
            format_bytes(usage.transient as u64)
        ));
    }
    text
}

/// The Timeline card, drawn after Power.
pub(super) fn pane(app: &mut SweepLoomApp, ui: &mut egui::Ui, tier: Tier) {
    let form = form(ui.available_height());
    let mut hint = hint(app.prefs.rewind.tray);
    if form != Form::Full {
        // No room for the summary under the rows: it goes in the hint.
        hint = format!("{hint}\n{}", summary(app));
    }
    let tier = if form == Form::Full {
        tier
    } else {
        Tier::Tight
    };
    let mut changed = false;
    card(
        ui,
        tier,
        (marks::POWER, "settings-timeline"),
        ("Timeline", &hint),
        |ui| {
            changed = match form {
                Form::Full => ctl::full(app, ui),
                Form::Compact => ctl::compact(app, ui),
                Form::Mini => ctl::mini(app, ui),
            };
            ctl::status(app, ui);
        },
    );
    if changed {
        app.persist_prefs();
    }
}
