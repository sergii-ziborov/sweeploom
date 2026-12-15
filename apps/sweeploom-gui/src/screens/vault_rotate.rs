//! The one-time card that offers to rotate the vault key. It follows the first rewrite of an older
//! vault copy on a drive: those copies held the Windows Hello unlock data, and a rewrite is not a
//! secure erase. Rotating makes that data useless. The card stays until it is answered: "Later",
//! or a key rotation that finished. Opening the dialog and cancelling it, or a rotation that
//! failed, leaves it waiting.

use eframe::egui;

use super::state::Dialog;
use crate::app::SweepLoomApp;
use crate::prefs::RotateOffer;
use crate::widgets;

/// What the banner and the dialog say about the old copies.
pub(super) const OFFER: &str = "Older copies of your vault on drives contained your Windows Hello unlock data. To make those copies useless, rotate the vault key. Hello and passkey unlock must be set up again after that.";

/// What rotating does and does not do (shown in the change-passphrase dialog it opens).
pub(super) const DIALOG_NOTE: &str = "Rotating replaces the encryption key and clears the Windows Hello and security-key unlock slots. Old copies of the vault still open with your old passphrase; choose a new passphrase as well to lock them out. A rewritten copy on a flash drive is not securely erased: the old bytes may remain there.";

/// The card is waiting for an answer.
pub(super) fn pending(app: &SweepLoomApp) -> bool {
    app.prefs.vault.rotate_offer == RotateOffer::Pending
}

/// The banner row: the offer and its two answers.
pub(super) fn row(app: &mut SweepLoomApp, ui: &mut egui::Ui, text: impl Fn(&mut egui::Ui, &str)) {
    text(ui, OFFER);
    if widgets::button(ui, "Rotate vault key\u{2026}", true).clicked() {
        rotate_now(app);
    }
    if widgets::button(ui, "Later", true).clicked() {
        answer(app);
    }
}

/// Open the change-passphrase dialog with the key rotation on and the explanation above it. The
/// offer is answered only when the rotation finishes (see [`settle`]).
fn rotate_now(app: &mut SweepLoomApp) {
    app.vault.pass_form.rotate = true;
    app.vault.pass_form.from_offer = true;
    app.vault.dialog = Some(Dialog::Passphrase);
}

/// A key rotation finished since the last frame (from this card or from the toolbar): the offer
/// is answered for good. Called each frame the banner slot is drawn; true while the card waits.
pub(super) fn settle(app: &mut SweepLoomApp) -> bool {
    if std::mem::take(&mut app.vault.banners.rotated) && pending(app) {
        answer(app);
    }
    pending(app)
}

/// "Later" or a finished rotation ends the offer for good.
fn answer(app: &mut SweepLoomApp) {
    app.prefs.vault.rotate_offer = RotateOffer::Done;
    app.persist_prefs();
    app.vault.banners.index = 0;
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::app::for_layout_tests;

    #[test]
    fn the_card_waits_after_a_strip_and_each_answer_ends_it_for_good() {
        let mut app = for_layout_tests();
        assert!(!pending(&app), "nothing was stripped yet");
        app.offer_key_rotation();
        assert!(pending(&app));
        answer(&mut app);
        assert!(!pending(&app));
        app.offer_key_rotation();
        assert!(!pending(&app), "an answered card never comes back");
        assert_eq!(app.prefs.vault.rotate_offer, RotateOffer::Done);
    }

    #[test]
    fn rotate_opens_the_passphrase_dialog_with_the_key_rotation_on() {
        let mut app = for_layout_tests();
        app.offer_key_rotation();
        app.vault.pass_form.rotate = false;
        rotate_now(&mut app);
        assert_eq!(app.vault.dialog, Some(Dialog::Passphrase));
        assert!(app.vault.pass_form.rotate && app.vault.pass_form.from_offer);
        assert!(pending(&app), "opening the dialog is not an answer");
    }

    #[test]
    fn only_a_finished_key_rotation_answers_the_offer() {
        use super::super::api::{Fail, FailKind};
        use super::super::jobs::Done;
        let ctx = egui::Context::default();
        let mut app = for_layout_tests();
        app.offer_key_rotation();
        // Cancel: the dialog closes, nothing ran.
        rotate_now(&mut app);
        app.vault.dialog = None;
        settle(&mut app);
        assert!(pending(&app), "cancelled");
        // The rotation failed (wrong passphrase).
        rotate_now(&mut app);
        let fail = Fail::of(FailKind::Passphrase, "Passphrase refused");
        let failed = Done::Failed {
            label: "passphrase",
            fail,
        };
        app.vault.apply(&ctx, failed);
        settle(&mut app);
        assert!(pending(&app), "failed");
        // A passphrase change without a new key does not make the old copies useless.
        app.vault.apply(&ctx, Done::Rekeyed(false));
        settle(&mut app);
        assert!(pending(&app), "the key was kept");
        app.vault.apply(&ctx, Done::Rekeyed(true));
        assert!(pending(&app), "answered when the screen settles it");
        settle(&mut app);
        assert_eq!(app.prefs.vault.rotate_offer, RotateOffer::Done);
        app.offer_key_rotation();
        assert!(!pending(&app), "an answered card never comes back");
    }

    #[test]
    fn a_rotation_while_no_offer_waits_does_not_answer_a_later_one() {
        let ctx = egui::Context::default();
        let mut app = for_layout_tests();
        app.vault
            .apply(&ctx, super::super::jobs::Done::Rekeyed(true));
        settle(&mut app);
        assert_eq!(app.prefs.vault.rotate_offer, RotateOffer::Idle);
        app.offer_key_rotation();
        assert!(pending(&app));
    }

    #[test]
    fn the_texts_say_what_rotating_does_and_does_not_do() {
        assert!(OFFER.contains("Windows Hello") && OFFER.contains("set up again"));
        assert!(
            DIALOG_NOTE.contains("old passphrase") && DIALOG_NOTE.contains("not securely erased")
        );
    }
}
