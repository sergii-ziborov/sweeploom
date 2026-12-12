//! MCP approvals banner (A.8). The row is built from structured fields in fixed widgets: the
//! operation, the item name and, for a passkey, the relying party, each cut to 40 characters and
//! stripped of control and bidi characters. The agent's free-text `detail` is never shown. Approve
//! takes two steps: Review opens a card, and Approve works one second after it opened.

use std::time::{Duration, Instant};

use eframe::egui::{self, Align2, RichText, vec2};

use super::api::PendingRow;
use super::parts::plain;
use crate::app::SweepLoomApp;
use crate::theme;
use crate::widgets;

/// How long Review must be open before Approve works.
const REVIEW_DELAY: Duration = Duration::from_secs(1);
/// How often `vault-pending/` is read while the screen is visible.
pub(crate) const POLL: Duration = Duration::from_secs(1);

/// The waiting requests and the Review state.
#[derive(Default)]
pub(crate) struct Approvals {
    pub(super) rows: Vec<PendingRow>,
    last_poll: Option<Instant>,
    pub(super) index: usize,
    review: Option<(String, Instant)>,
}

/// The three fixed fields of a request, safe to draw.
#[derive(Debug, PartialEq, Eq)]
pub(crate) struct Shown {
    pub op: String,
    pub name: String,
    pub site: Option<String>,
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
        site: row.rp_id.as_deref().map(|site| plain(site, 40)),
    }
}

impl Approvals {
    /// A request is waiting.
    pub(crate) fn any(&self) -> bool {
        !self.rows.is_empty()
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
        return;
    };
    let shown = describe(&current);
    let mut line = format!("{}: {}", shown.op, shown.name);
    if let Some(site) = &shown.site {
        line.push_str(&format!(" for {site}"));
    }
    let waiting = app.vault.approvals.rows.len();
    if waiting > 1 {
        line.push_str(&format!("  ({waiting} waiting)"));
    }
    let width = (ui.available_width() - 190.0).max(60.0);
    ui.add_sized(
        vec2(width, 20.0),
        egui::Label::new(RichText::new(line).size(13.0).strong()).truncate(),
    );
    let now = Instant::now();
    let reviewing = app.vault.approvals.reviewing(&current.id);
    if reviewing {
        let ready = app.vault.approvals.approve_ready(&current.id, now);
        if widgets::button(ui, "Approve", ready).clicked() {
            app.vault.decide(&current.id, true);
        }
        ui.ctx().request_repaint_after(Duration::from_millis(250));
    } else if widgets::button(ui, "Review", true).clicked() {
        app.vault.approvals.open_review(now);
    }
    if widgets::button(ui, "Deny", true).clicked() {
        app.vault.decide(&current.id, false);
    }
    if reviewing {
        review_card(ui.ctx(), rect, &current);
    }
}

/// The 3-line card under the banner. It floats, so the layout does not move.
fn review_card(ctx: &egui::Context, banner: egui::Rect, row: &PendingRow) {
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
                    ui.label(RichText::new(format!("Site: {site}")).size(13.0));
                    widgets::caption(
                        ui,
                        format!("Requested by an MCP client ({process}). Approve only if you asked for it."),
                    );
                });
        });
}

impl super::state::VaultScreen {
    /// Approve or deny a request, then read the folder again.
    pub(super) fn decide(&mut self, id: &str, approve: bool) {
        if self.api.decide(id, approve).is_err() {
            self.toasts.info("That request is gone.", Instant::now());
        }
        self.approvals.close_review();
        self.approvals.set(self.api.pending(), Instant::now());
        self.api.touch();
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn pending(id: &str, op: &str, name: &str, rp: Option<&str>) -> PendingRow {
        PendingRow {
            id: id.into(),
            op: op.into(),
            name: name.into(),
            rp_id: rp.map(str::to_owned),
            process: None,
        }
    }

    #[test]
    fn a_request_is_described_by_fixed_fields_cut_and_cleaned() {
        let long = "x".repeat(80);
        let shown = describe(&pending(
            "1",
            "passkey",
            &format!("a\u{202e}{long}"),
            Some("example.com"),
        ));
        assert_eq!(shown.op, "Create passkey");
        assert_eq!(shown.name.chars().count(), 40);
        assert!(!shown.name.contains('\u{202e}'));
        assert_eq!(shown.site.as_deref(), Some("example.com"));
        assert_eq!(
            describe(&pending("2", "token", "openai", None)).op,
            "Reveal token"
        );
    }

    #[test]
    fn approve_waits_a_second_after_review_opened() {
        let mut approvals = Approvals::default();
        let t0 = Instant::now();
        approvals.set(vec![pending("1", "token", "openai", None)], t0);
        assert!(!approvals.approve_ready("1", t0), "review is not open yet");
        approvals.open_review(t0);
        assert!(approvals.reviewing("1"));
        assert!(!approvals.approve_ready("1", t0 + Duration::from_millis(900)));
        assert!(approvals.approve_ready("1", t0 + Duration::from_secs(1)));
    }

    #[test]
    fn a_review_of_a_request_that_vanished_closes() {
        let mut approvals = Approvals::default();
        let t0 = Instant::now();
        approvals.set(vec![pending("1", "token", "a", None)], t0);
        approvals.open_review(t0);
        approvals.set(Vec::new(), t0 + POLL);
        assert!(!approvals.reviewing("1") && !approvals.any());
        assert!(approvals.due(t0 + POLL + POLL));
    }
}
