//! Unlock mode of the Quick Fill picker: the passphrase box and, when this PC has a Windows Hello
//! slot for the vault, an "Unlock with Windows Hello" button. Moved out of `quick_fill_ui.rs`.

use eframe::egui::{self, TextEdit};
use zeroize::Zeroizing;

use super::{Action, Keys};
use crate::quick_fill::Picker;
use crate::widgets;

/// The passphrase box and its buttons. Windows Hello sends an empty passphrase, which the unlock
/// worker reads as "use Hello".
pub(super) fn body(ui: &mut egui::Ui, picker: &mut Picker, keys: &Keys) -> Action {
    ui.add_space(8.0);
    ui.label("The vault is locked. Enter the passphrase to open it.");
    let edit = ui.add(
        TextEdit::singleline(&mut picker.passphrase)
            .password(true)
            .desired_width(f32::INFINITY)
            .hint_text("Passphrase"),
    );
    if keys.first {
        edit.request_focus();
    }
    let ready = !picker.working && !picker.passphrase.is_empty();
    let mut action = Action::None;
    ui.horizontal(|ui| {
        if (widgets::button(ui, "Unlock", ready).clicked() || (keys.enter && ready)) && ready {
            action = Action::Unlock(Zeroizing::new(std::mem::take(&mut picker.passphrase)));
        }
        if widgets::button(ui, "Cancel", true).clicked() {
            action = Action::Cancel;
        }
    });
    if picker.hello
        && widgets::button(
            ui,
            &format!(
                "Unlock with {}",
                crate::os_words::biometric().unwrap_or("Windows Hello")
            ),
            !picker.working,
        )
        .clicked()
    {
        action = Action::Unlock(Zeroizing::new(String::new()));
    }
    action
}
