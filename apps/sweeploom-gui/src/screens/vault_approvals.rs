//! MCP approvals banner (A.8). The requests come from the app's control pipe, never from files.
//! The row is built from structured fields in fixed widgets: the operation, the item name and, for
//! a passkey, the relying party (a host, never cut from the right), each cut to 40 characters and stripped of control and bidi
//! characters. The agent's free-text `detail` is never shown. Approve takes two steps: Review opens
//! a card, and Approve works one second after it opened; then Windows Hello confirms where it can
//! prompt. The card's note comes from the same Hello verifier check the approval makes: without
//! Hello it warns that anything running as the user can click the button; with a busy Hello it
//! says the approval will be refused until Hello answers. Without an unlocked vault the card says
//! to unlock it; a request bound to another vault than the unlocked one says so. Approve stays
//! off in both. The relying party is shown in full (a request names at most 64 characters); a
//! longer one would be cut from the left, never from the right.

use std::time::{Duration, Instant};

use eframe::egui::{self, Align2, RichText, vec2};
use sweeploom_oskit::hello::Verifier;
use sweeploom_vault::{MAX_HOST, shown_host};

use super::api::{Binding, PendingRow};
use super::parts::plain;
use crate::app::SweepLoomApp;
use crate::theme;
use crate::widgets;

/// How long Review must be open before Approve works.
const REVIEW_DELAY: Duration = Duration::from_secs(1);
/// How often the control pipe's requests are read while the screen is visible.
pub(crate) const POLL: Duration = Duration::from_secs(1);

/// The waiting requests and the Review state.
#[derive(Default)]
pub(crate) struct Approvals {
    pub(super) rows: Vec<PendingRow>,
    last_poll: Option<Instant>,
    pub(super) index: usize,
    review: Option<(String, Instant)>,
    /// The request whose answer is on a worker (the Hello prompt may be open).
    deciding: Option<String>,
    /// Why requests cannot reach the app, shown in the banner.
    pub(super) warning: Option<String>,
}

/// Under the card when there is no Windows Hello to confirm the click.
pub(crate) const CLICK_WARNING: &str = "Anything running as you can click this button.";
/// Under the card when a vault is unlocked and the request is bound to another one.
pub(crate) const FOREIGN: &str = "This request came from another vault.";
/// Under the card when no vault is unlocked, so the request cannot be checked yet.
pub(crate) const LOCKED: &str = "Unlock the vault to approve.";
/// Under the card when Windows Hello is there but not answering.
pub(crate) const HELLO_BUSY: &str =
    "Windows Hello is not answering. Approve asks it again and refuses until it confirms.";

/// The note under the card, from the verifier state the approval itself checks. `None`: Hello
/// will prompt. Not known yet counts as no Hello.
#[must_use]
pub(crate) fn confirm_note(verifier: Option<Verifier>) -> Option<&'static str> {
    match verifier {
        Some(Verifier::Ready) => None,
        Some(Verifier::Unusable) => Some(HELLO_BUSY),
        Some(Verifier::Absent) | None => Some(CLICK_WARNING),
    }
}

/// The note under the card: the vault state first, then what confirms the click.
#[must_use]
pub(crate) fn card_note(binding: Binding, verifier: Option<Verifier>) -> Option<&'static str> {
    match binding {
        Binding::Locked => Some(LOCKED),
        Binding::Foreign => Some(FOREIGN),
        Binding::Bound => confirm_note(verifier),
    }
}

/// The fixed fields of a request, safe to draw.
#[derive(Debug, PartialEq, Eq)]
pub(crate) struct Shown {
    pub op: String,
    pub name: String,
    pub site: Option<String>,
    pub account: Option<String>,
}

/// What a request looks like on screen.
#[must_use]
pub(crate) fn describe(row: &PendingRow) -> Shown {
    let op = match row.op.as_str() {
        "token" => "Reveal token".to_owned(),
        "password" => "Reveal password".to_owned(),
        "passkey" => "Create passkey".to_owned(),
        other => plain(other, 40),
    };
    Shown {
        op,
        name: plain(&row.name, 40),
        site: row.rp_id.as_deref().map(|site| shown_host(site, MAX_HOST)),
        account: row.user_name.as_deref().map(|user| plain(user, 40)),
    }
}

/// The banner text: the site before the item in quotes, so a name cannot pass for the site and a
/// banner that has to clip loses the end of the name, never the end of the host.
#[must_use]
pub(crate) fn banner_line(row: &PendingRow, waiting: usize) -> String {
    let shown = describe(row);
    let mut line = match &shown.site {
        Some(site) => format!("{} for {site}: \"{}\"", shown.op, shown.name),
        None => format!("{}: \"{}\"", shown.op, shown.name),
    };
    if waiting > 1 {
        line.push_str(&format!("  ({waiting} waiting)"));
    }
    line
}

impl Approvals {
    /// A request is waiting, or the banner has a warning about the pipe.
    pub(crate) fn any(&self) -> bool {
        !self.rows.is_empty() || self.warning.is_some()
    }

    /// The answer to `id` is on its way.
    pub(crate) fn deciding(&self, id: &str) -> bool {
        self.deciding.as_deref() == Some(id)
    }

    /// Time to read the folder again.
    pub(crate) fn due(&self, now: Instant) -> bool {
        self.last_poll
            .is_none_or(|at| now.duration_since(at) >= POLL)
    }

    /// The oldest request, or the one "n more" moved to.
    pub(crate) fn current(&self) -> Option<&PendingRow> {
        self.rows
            .get(self.index.min(self.rows.len().saturating_sub(1)))
    }

    /// New rows from the folder. A Review of a request that is gone closes.
    pub(crate) fn set(&mut self, rows: Vec<PendingRow>, now: Instant) {
        self.last_poll = Some(now);
        self.rows = rows;
        if let Some((id, _)) = &self.review
            && !self.rows.iter().any(|row| &row.id == id)
        {
            self.review = None;
        }
        if let Some(id) = &self.deciding
            && !self.rows.iter().any(|row| &row.id == id)
        {
            self.deciding = None;
        }
    }

    /// Open Review for the current request.
    pub(crate) fn open_review(&mut self, now: Instant) {
        if let Some(row) = self.current() {
            self.review = Some((row.id.clone(), now));
        }
    }

    /// Review is open for `id`.
    pub(crate) fn reviewing(&self, id: &str) -> bool {
        self.review.as_ref().is_some_and(|(open, _)| open == id)
    }

    /// Approve works: Review has been open for a second.
    pub(crate) fn approve_ready(&self, id: &str, now: Instant) -> bool {
        self.review
            .as_ref()
            .is_some_and(|(open, since)| open == id && now.duration_since(*since) >= REVIEW_DELAY)
    }

    /// Close Review.
    pub(crate) fn close_review(&mut self) {
        self.review = None;
    }
}

/// The banner row: what is asked, Review or Approve, and Deny.
pub(super) fn row(app: &mut SweepLoomApp, ui: &mut egui::Ui, rect: egui::Rect) {
    let Some(current) = app.vault.approvals.current().cloned() else {
        if let Some(text) = app.vault.approvals.warning.clone() {
            ui.add(egui::Label::new(RichText::new(text).size(13.0).strong()).truncate());
        }
        return;
    };
    let line = banner_line(&current, app.vault.approvals.rows.len());
    let width = (ui.available_width() - 190.0).max(60.0);
    ui.add_sized(
        vec2(width, 20.0),
        egui::Label::new(RichText::new(line).size(13.0).strong()).truncate(),
    );
    let now = Instant::now();
    let reviewing = app.vault.approvals.reviewing(&current.id);
    let idle = !app.vault.approvals.deciding(&current.id);
    if reviewing {
        let ready = idle
            && current.binding.approvable()
            && app.vault.approvals.approve_ready(&current.id, now);
        if widgets::button(ui, "Approve", ready).clicked() {
            app.vault.decide(ui.ctx(), &current.id, true);
        }
        ui.ctx().request_repaint_after(Duration::from_millis(250));
    } else if widgets::button(ui, "Review", idle).clicked() {
        app.vault.approvals.open_review(now);
    }
    if widgets::button(ui, "Deny", idle).clicked() {
        app.vault.decide(ui.ctx(), &current.id, false);
    }
    if reviewing {
        let note = card_note(current.binding, app.vault.hello.verifier);
        review_card(ui.ctx(), rect, &current, note);
    }
}

/// The 3-line card under the banner. It floats, so the layout does not move.
fn review_card(ctx: &egui::Context, banner: egui::Rect, row: &PendingRow, note: Option<&str>) {
    let shown = describe(row);
    let process = row
        .process
        .as_deref()
        .map_or_else(|| "unknown process".to_owned(), |name| plain(name, 40));
    egui::Area::new(egui::Id::new("vault.approval.review"))
        .order(egui::Order::Foreground)
        .pivot(Align2::LEFT_TOP)
        .fixed_pos(banner.left_bottom() + vec2(0.0, 4.0))
        .show(ctx, |ui| {
            egui::Frame::popup(ui.style())
                .fill(theme::card_fill(ui))
                .show(ui, |ui| {
                    ui.set_width((banner.width() - 24.0).clamp(240.0, 420.0));
                    ui.label(RichText::new(format!("Operation: {}", shown.op)).size(13.0));
                    ui.label(RichText::new(format!("Item: {}", shown.name)).size(13.0));
                    let site = shown.site.as_deref().unwrap_or("none");
                    let site = match &shown.account {
                        Some(account) => format!("Site: {site} as {account}"),
                        None => format!("Site: {site}"),
                    };
                    ui.label(RichText::new(site).size(13.0));
                    widgets::caption(
                        ui,
                        format!("Requested by an MCP client ({process}). Approve only if you asked for it."),
                    );
                    if let Some(note) = note {
                        widgets::caption(ui, note);
                    }
                });
        });
}

impl super::state::VaultScreen {
    /// Approve or deny a request on the worker: approve may open the Hello prompt.
    pub(super) fn decide(&mut self, ctx: &egui::Context, id: &str, approve: bool) {
        self.approvals.deciding = Some(id.to_owned());
        self.approvals.close_review();
        let id = id.to_owned();
        self.run(ctx, super::jobs::Job::Decide { id, approve });
    }

    /// The answer went out (or failed): read the requests again.
    pub(super) fn decided(&mut self) {
        self.approvals.deciding = None;
        self.approvals.set(self.api.pending(), Instant::now());
        self.api.touch();
    }
}

#[cfg(test)]
#[path = "vault_approvals_tests.rs"]
mod tests;
