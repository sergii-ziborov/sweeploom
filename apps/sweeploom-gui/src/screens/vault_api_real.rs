//! The real [`VaultApi`]: the vault crate, DPAPI sealing, Windows Hello through oskit.

use std::path::{Path, PathBuf};
use std::time::Duration;

use sweeploom_vault::{
    Dek, ImportRow, Item, ItemDraft, ItemSummary, Layout, RowStatus, Saved, SessionSeal,
};
use zeroize::Zeroizing;

use super::{Candidate, Fail, FailKind, HelloApi, PendingRow, Probe, Res, SessionState, VaultApi};

/// The vault crate and the OS, as people get them.
pub(crate) struct RealApi {
    seal: Box<dyn SessionSeal>,
    hello: Box<dyn HelloApi>,
}

#[path = "vault_api_more.rs"]
mod more;

#[cfg(test)]
#[path = "vault_api_decide_tests.rs"]
mod decide_tests;

use more::{OskitHello, now_ms, pending_rows, random, sync_report};

impl RealApi {
    pub(crate) fn new() -> Self {
        Self {
            seal: crate::quick_fill_job::seal(),
            hello: Box::new(OskitHello),
        }
    }

    /// With a different Hello, for tests of the Hello flow.
    #[cfg(test)]
    pub(crate) fn with_hello(hello: Box<dyn HelloApi>) -> Self {
        Self {
            seal: Box::new(sweeploom_vault::PlainSeal),
            hello,
        }
    }

    fn open(&self) -> Res<(PathBuf, Dek)> {
        Layout::current()
            .load_session_with(self.seal.as_ref())?
            .ok_or_else(|| Fail::of(FailKind::Locked, "The vault is locked."))
    }

    fn start(&self, folder: &Path, dek: &Dek, idle: Option<Duration>) -> Res<()> {
        super::save_session(self.seal.as_ref(), folder, dek, idle)?;
        Ok(())
    }
}

impl VaultApi for RealApi {
    fn saved_folder(&self) -> Option<PathBuf> {
        Layout::current().folder().ok().flatten()
    }

    fn probe(&self, folder: &Path) -> Probe {
        if sweeploom_vault::vault_file(folder).is_file() {
            Probe::Present
        } else if folder.is_dir() {
            Probe::NoFile
        } else {
            Probe::Missing
        }
    }

    fn session(&self) -> Option<SessionState> {
        let layout = Layout::current();
        let (folder, _dek) = layout.load_session_with(self.seal.as_ref()).ok()??;
        let locks_in = layout.session_info().ok().flatten().and_then(|info| {
            (info.idle_s > 0).then(|| {
                let now = now_ms();
                let used = now.saturating_sub(info.last_used_ms).max(0);
                let limit = i64::from(info.idle_s).saturating_mul(1000);
                Duration::from_millis(limit.saturating_sub(used).max(0) as u64)
            })
        });
        Some(SessionState { folder, locks_in })
    }

    fn create(&self, folder: &Path, pass: &str, idle: Option<Duration>) -> Res<()> {
        sweeploom_vault::create_with(folder, pass, super::params())?;
        self.unlock(folder, pass, idle)
    }

    fn unlock(&self, folder: &Path, pass: &str, idle: Option<Duration>) -> Res<()> {
        let dek = sweeploom_vault::unlock(folder, pass)?;
        self.start(folder, &dek, idle)
    }

    fn lock(&self) {
        let _ = Layout::current().clear_session();
    }

    fn touch(&self) {
        let _ = Layout::current().touch();
    }

    fn renew_idle(&self, idle: Option<Duration>) -> Res<()> {
        let (folder, dek) = self.open()?;
        self.start(&folder, &dek, idle)
    }

    fn summaries(&self, now_ms: i64, old_days: u32) -> Res<Vec<ItemSummary>> {
        let (folder, dek) = self.open()?;
        Ok(sweeploom_vault::summaries(&folder, &dek, now_ms, old_days)?)
    }

    fn item(&self, name: &str) -> Res<Item> {
        let (folder, dek) = self.open()?;
        Ok(sweeploom_vault::item(&folder, &dek, name)?)
    }

    fn secret(&self, name: &str, field: &str) -> Res<Zeroizing<String>> {
        let (folder, dek) = self.open()?;
        Ok(sweeploom_vault::field_secret(&folder, &dek, name, field)?)
    }

    fn save(&self, draft: &ItemDraft, now_ms: i64) -> Res<Saved> {
        let (folder, dek) = self.open()?;
        Ok(sweeploom_vault::save_item(&folder, &dek, draft, now_ms)?)
    }

    fn set_favorite(&self, name: &str, on: bool) -> Res<()> {
        let (folder, dek) = self.open()?;
        Ok(sweeploom_vault::set_favorite(&folder, &dek, name, on)?)
    }

    fn trash(&self, name: &str, now_ms: i64) -> Res<()> {
        let (folder, dek) = self.open()?;
        Ok(sweeploom_vault::trash_item(&folder, &dek, name, now_ms)?)
    }

    fn restore(&self, name: &str) -> Res<()> {
        let (folder, dek) = self.open()?;
        Ok(sweeploom_vault::restore_item(&folder, &dek, name)?)
    }

    fn purge(&self, name: &str) -> Res<()> {
        let (folder, dek) = self.open()?;
        Ok(sweeploom_vault::purge_item(&folder, &dek, name)?)
    }

    fn purge_old(&self, older_than_ms: i64) -> Res<usize> {
        let (folder, dek) = self.open()?;
        Ok(sweeploom_vault::purge_trash(&folder, &dek, older_than_ms)?)
    }

    fn classify(&self, rows: &[ImportRow]) -> Res<Vec<RowStatus>> {
        let (folder, dek) = self.open()?;
        Ok(sweeploom_vault::classify(&folder, &dek, rows)?)
    }

    fn import(&self, rows: Vec<ImportRow>, now_ms: i64) -> Res<usize> {
        let (folder, dek) = self.open()?;
        Ok(sweeploom_vault::import(&folder, &dek, rows, now_ms)?)
    }

    fn check_pass(&self, pass: &str) -> Res<()> {
        let (folder, _dek) = self.open()?;
        sweeploom_vault::unlock(&folder, pass)?;
        Ok(())
    }

    fn use_folder(&self, folder: &Path) -> Res<()> {
        Ok(Layout::current().save_folder(folder)?)
    }

    fn change_passphrase(&self, new: &str, rotate: bool) -> Res<bool> {
        let (folder, dek) = self.open()?;
        let rotated =
            sweeploom_vault::change_passphrase(&folder, &dek, new, super::params(), rotate)?;
        match rotated.new_dek {
            Some(fresh) => {
                // Keep the auto-lock limit of the session being replaced; `None` would
                // mean "never".
                let layout = Layout::current();
                let idle = layout
                    .session_info()
                    .ok()
                    .flatten()
                    .filter(|info| info.idle_s > 0)
                    .map(|info| Duration::from_secs(u64::from(info.idle_s)));
                let _ = layout.clear_session();
                self.start(&folder, &fresh, idle)?;
                Ok(true)
            }
            None => Ok(false),
        }
    }

    fn pins(&self) -> Res<Vec<String>> {
        Ok(sweeploom_vault::list_pins()?
            .into_iter()
            .map(|pin| format!("{}  {}  {}", pin.name, pin.repo, pin.paths.join(" ")))
            .collect())
    }

    fn pin(&self, name: &str, repo: &Path, paths: &[String]) -> Res<()> {
        Ok(sweeploom_vault::store_pin(name, repo, paths)?)
    }

    fn sync_pins(&self) -> Res<String> {
        let (folder, dek) = self.open()?;
        sync_report(&folder, &dek)
    }

    fn pending(&self) -> Vec<PendingRow> {
        pending_rows()
    }

    fn decide(&self, id: &str, approve: bool) -> Res<()> {
        more::decide(self.hello.as_ref(), id, approve)
    }

    fn control_warning(&self) -> Option<String> {
        crate::keyd::hub().warning()
    }
    fn candidates(&self, folder: &Path) -> Vec<Candidate> {
        super::super::restore::scan(folder)
    }

    fn restore_from(&self, folder: &Path, file: &Path, pass: &str) -> Res<()> {
        super::super::restore::restore(folder, file, pass)
    }

    fn hello_supported(&self) -> bool {
        self.hello.supported()
    }

    fn hello_slot(&self, folder: &Path) -> bool {
        self.device()
            .ok()
            .and_then(|device| sweeploom_vault::hello_slot(folder, &device).ok().flatten())
            .is_some()
    }

    fn hello_bind(&self) -> Res<()> {
        let (folder, dek) = self.open()?;
        let device = self.device()?;
        let key = format!(
            "SweepLoom Vault {} {device}",
            sweeploom_vault::vault_id(&folder)?
        );
        let mut challenge = [0_u8; 32];
        challenge.copy_from_slice(&random(32));
        let _ = self.hello.delete(&key);
        self.hello.create(&key)?;
        let first = self.hello.sign(&key, &challenge)?;
        let second = self.hello.sign(&key, &challenge)?;
        if first != second {
            let _ = self.hello.delete(&key);
            return Err(Fail::other(
                "Windows Hello on this PC cannot unlock the vault. Use the passphrase.",
            ));
        }
        Ok(sweeploom_vault::bind_hello(
            &folder, &dek, &device, &key, &challenge, &first,
        )?)
    }

    fn hello_unlock(&self, folder: &Path, idle: Option<Duration>) -> Res<()> {
        let device = self.device()?;
        let view = sweeploom_vault::hello_slot(folder, &device)?
            .ok_or_else(|| Fail::other("Windows Hello is not set up for this vault."))?;
        let signature = self.hello.sign(&view.key_name, &view.challenge)?;
        let dek = sweeploom_vault::unlock_hello(folder, &device, &signature)?;
        self.start(folder, &dek, idle)
    }

    fn hello_remove(&self) -> Res<()> {
        let (folder, dek) = self.open()?;
        let device = self.device()?;
        if let Some(view) = sweeploom_vault::hello_slot(&folder, &device)? {
            let _ = self.hello.delete(&view.key_name);
            sweeploom_vault::unbind_hello(&folder, &dek, &device)?;
        }
        Ok(())
    }

    fn prf_unlock(&self, folder: &Path, idle: Option<Duration>) -> Res<()> {
        let dek = sweeploom_vault::unlock_platform_prf(folder)?;
        self.start(folder, &dek, idle)
    }

    fn prf_bind(&self) -> Res<()> {
        let (folder, dek) = self.open()?;
        Ok(sweeploom_vault::bind_platform_prf(
            &folder,
            &dek,
            sweeploom_vault::UNLOCK_RP,
        )?)
    }
}
