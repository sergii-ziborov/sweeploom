//! The one-time card that offers to rotate the vault key. It follows the first rewrite of an older
//! vault copy on a drive: those copies held the Windows Hello unlock data, and a rewrite is not a
//! secure erase. Rotating makes that data useless. The card shows once; both buttons answer it.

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

/// Open the change-passphrase dialog with the key rotation on and the explanation above it.
fn rotate_now(app: &mut SweepLoomApp) {
    answer(app);
    app.vault.pass_form.rotate = true;
    app.vault.pass_form.from_offer = true;
    app.vault.dialog = Some(Dialog::Passphrase);
}

/// Either button ends the offer for good.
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
        assert!(!pending(&app));
    }

    #[test]
    fn the_texts_say_what_rotating_does_and_does_not_do() {
        assert!(OFFER.contains("Windows Hello") && OFFER.contains("set up again"));
        assert!(
            DIALOG_NOTE.contains("old passphrase") && DIALOG_NOTE.contains("not securely erased")
        );
    }
}
