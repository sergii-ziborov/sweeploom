//! Accessors the Settings screen and the tray use. They hide the fields of VaultScreen.

use super::state::{Dialog, LockReason, VaultScreen};

impl VaultScreen {
    /// A session is open.
    pub(crate) fn is_unlocked(&self) -> bool {
        self.unlocked
    }

    /// Whether Windows Hello works on this PC, once the worker has asked.
    pub(crate) fn hello_supported(&self) -> Option<bool> {
        self.hello.supported
    }

    /// This PC has a Hello slot for the vault.
    pub(crate) fn hello_slot(&self) -> bool {
        self.hello.slot
    }

    /// Set Hello up (`true`) or remove it.
    pub(crate) fn set_hello(&mut self, ctx: &eframe::egui::Context, on: bool) {
        self.run(ctx, super::jobs::Job::from_hello(on));
    }

    /// Bind the Touch ID or passkey that opens this vault (macOS).
    pub(crate) fn bind_prf(&mut self, ctx: &eframe::egui::Context) {
        self.run(ctx, super::jobs::Job::PrfBind);
    }

    /// Open the change-passphrase dialog.
    pub(crate) fn ask_passphrase(&mut self) {
        self.dialog = Some(Dialog::Passphrase);
    }

    /// The vault folder as typed or saved.
    pub(crate) fn folder_text(&self) -> &str {
        self.folder.trim()
    }

    /// "Upgraded to format 2", when this session did it.
    pub(crate) fn upgrade_note(&self) -> Option<String> {
        let backup = self.banners.migrated.as_ref()?;
        let name = backup.file_name()?.to_string_lossy().into_owned();
        Some(format!(
            "Upgraded to format 2. The old file is kept as {name}."
        ))
    }

    /// Choose another vault folder: lock first, then ask for the folder.
    pub(crate) fn change_folder(&mut self, grant: Option<std::path::PathBuf>) {
        self.lock_now(LockReason::User);
        self.pick_folder(grant, false);
    }
}
