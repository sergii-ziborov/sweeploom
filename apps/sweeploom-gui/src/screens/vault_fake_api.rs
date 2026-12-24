//! The VaultApi of the fake vault: every call works on the in-memory store.

use std::path::{Path, PathBuf};
use std::time::Duration;

use sweeploom_vault::{Field, FieldKind, FieldMeta, Item, ItemDraft, ItemSummary, Saved};
use zeroize::Zeroizing;

use std::sync::{Mutex, PoisonError};

use super::{FakeApi, FakeItem, PASSPHRASE, Store, demo, item, meta};
use crate::screens::vault::api::{
    Candidate, Fail, FailKind, PendingRow, Probe, Res, SessionState, VaultApi,
};

impl FakeApi {
    /// The eleven demo items, vault open.
    pub(crate) fn demo(now: i64) -> Self {
        Self {
            inner: Mutex::new(Store {
                items: demo(now),
                open: true,
                ..Store::default()
            }),
        }
    }

    /// A vault with no items that opens with [`PASSPHRASE`].
    pub(crate) fn empty() -> Self {
        Self {
            inner: Mutex::new(Store::default()),
        }
    }

    /// A request waiting for approval.
    pub(crate) fn add_pending(&self, row: PendingRow) {
        self.store().pending.push(row);
    }

    fn store(&self) -> std::sync::MutexGuard<'_, Store> {
        self.inner.lock().unwrap_or_else(PoisonError::into_inner)
    }

    #[cfg(test)]
    pub(crate) fn fail_sessions(&self, fail: Fail) {
        self.store().session_error = Some(fail);
    }

    #[cfg(test)]
    pub(crate) fn fail_folder_writes(&self, fail: Fail) {
        self.store().folder_error = Some(fail);
    }

    fn open(&self) -> Res<std::sync::MutexGuard<'_, Store>> {
        let store = self.store();
        if store.open {
            Ok(store)
        } else {
            Err(Fail::of(FailKind::Locked, "The vault is locked."))
        }
    }
}

fn find<'a>(store: &'a mut Store, name: &str) -> Res<&'a mut FakeItem> {
    store
        .items
        .iter_mut()
        .find(|item| item.summary.name == name)
        .ok_or_else(|| Fail::other("That item is not there."))
}

impl VaultApi for FakeApi {
    fn saved_folder(&self) -> Option<PathBuf> {
        Some(PathBuf::from("D:\\Vault"))
    }
    fn probe(&self, _: &Path) -> Probe {
        Probe::Present
    }
    fn session(&self) -> Res<Option<SessionState>> {
        let store = self.store();
        if let Some(fail) = &store.session_error {
            return Err(fail.clone());
        }
        Ok(store.open.then(|| SessionState {
            folder: PathBuf::from("D:\\Vault"),
            locks_in: Some(Duration::from_secs(28 * 60)),
        }))
    }
    fn create(&self, folder: &Path, pass: &str, idle: Option<Duration>) -> Res<()> {
        self.unlock(folder, pass, idle)
    }
    fn unlock(&self, _: &Path, pass: &str, _: Option<Duration>) -> Res<()> {
        if pass != PASSPHRASE {
            return Err(Fail::of(FailKind::Passphrase, "Passphrase refused"));
        }
        self.store().open = true;
        Ok(())
    }
    fn lock(&self) {
        self.store().open = false;
    }
    fn touch(&self) {}
    fn use_folder(&self, _: &Path) -> Res<()> {
        match &self.store().folder_error {
            Some(fail) => Err(fail.clone()),
            None => Ok(()),
        }
    }
    fn summaries(&self, _: i64, _: u32) -> Res<Vec<ItemSummary>> {
        Ok(self
            .open()?
            .items
            .iter()
            .map(|item| item.summary.clone())
            .collect())
    }
    fn item(&self, name: &str) -> Res<Item> {
        let mut store = self.open()?;
        let it = find(&mut store, name)?;
        let s = &it.summary;
        Ok(Item {
            name: s.name.clone(),
            title: s.title.clone(),
            category: s.category,
            fields: s
                .fields
                .iter()
                .map(|m| Field {
                    id: m.id.clone(),
                    label: m.label.clone(),
                    kind: m.kind,
                    value: Zeroizing::new(it.secrets.get(&m.id).cloned().unwrap_or_default()),
                })
                .collect(),
            notes: Zeroizing::new(it.notes.clone()),
            tags: s.tags.clone(),
            favorite: s.favorite,
            targets: s.targets.clone(),
            sequence: s.sequence.clone(),
            created_ms: it.created_ms,
            modified_ms: s.modified_ms,
            secret_changed_ms: None,
            trashed_ms: None,
            history: Vec::new(),
        })
    }
    fn secret(&self, name: &str, field: &str) -> Res<Zeroizing<String>> {
        let mut store = self.open()?;
        let value = find(&mut store, name)?.secrets.get(field).cloned();
        value
            .map(Zeroizing::new)
            .ok_or_else(|| Fail::other("That field is not there."))
    }
    fn save(&self, draft: &ItemDraft, now: i64) -> Res<Saved> {
        let mut store = self.open()?;
        let name = draft
            .name
            .clone()
            .unwrap_or_else(|| format!("item-{}", store.items.len() + 1));
        if let Some(base) = draft.base_modified_ms
            && find(&mut store, &name).map(|it| it.summary.modified_ms)? != base
        {
            return Err(Fail::of(
                FailKind::Changed,
                "This item changed elsewhere. Your edits are kept; review and save again.",
            ));
        }
        let mut old = store
            .items
            .iter()
            .position(|it| it.summary.name == name)
            .map(|at| store.items.remove(at));
        let mut secrets = old
            .as_ref()
            .map(|it| it.secrets.clone())
            .unwrap_or_default();
        let fields: Vec<(FieldMeta, &str)> = Vec::new();
        let mut made = item(
            (&name, &draft.title, draft.category),
            "",
            fields,
            &[],
            0,
            now,
        );
        for field in &draft.fields {
            if !draft.keep.contains(&field.id) {
                secrets.insert(field.id.clone(), field.value.to_string());
            }
            let len = secrets.get(&field.id).map_or(0, String::len);
            made.summary
                .fields
                .push(meta(&field.id, &field.label, field.kind, len));
            let plain = !field.kind.is_secret()
                && !matches!(field.kind, FieldKind::MonthYear | FieldKind::Note);
            if plain {
                made.summary
                    .non_secret
                    .push((field.id.clone(), field.value.to_string()));
            }
        }
        made.secrets = secrets;
        made.summary.tags = draft.tags.clone();
        made.summary.favorite = draft.favorite;
        made.summary.targets = draft.targets.clone();
        made.summary.sequence = draft.sequence.clone();
        made.summary.has_totp = draft.fields.iter().any(|f| f.kind == FieldKind::Totp);
        made.notes = draft.notes.to_string();
        made.created_ms = old.take().map_or(now, |it| it.created_ms);
        store.items.push(made);
        Ok(Saved {
            name,
            migrated: None,
        })
    }
    fn set_favorite(&self, name: &str, on: bool) -> Res<()> {
        let mut store = self.open()?;
        find(&mut store, name)?.summary.favorite = on;
        Ok(())
    }
    fn trash(&self, name: &str, now: i64) -> Res<()> {
        let mut store = self.open()?;
        find(&mut store, name)?.summary.trashed = true;
        store.trashed_at.insert(name.to_owned(), now);
        Ok(())
    }
    fn restore(&self, name: &str) -> Res<()> {
        let mut store = self.open()?;
        find(&mut store, name)?.summary.trashed = false;
        Ok(())
    }
    fn purge(&self, name: &str) -> Res<()> {
        let mut store = self.open()?;
        if !find(&mut store, name)?.summary.trashed {
            return Err(Fail::other("Only trashed items can be deleted for good."));
        }
        store.items.retain(|it| it.summary.name != name);
        Ok(())
    }
    fn purge_old(&self, _: i64) -> Res<usize> {
        Ok(0)
    }
    fn pending(&self) -> Vec<PendingRow> {
        self.store().pending.clone()
    }
    fn decide(&self, id: &str, _: bool) -> Res<()> {
        self.store().pending.retain(|row| row.id != id);
        Ok(())
    }
    fn candidates(&self, _: &Path) -> Vec<Candidate> {
        ["vault.slv.4120.7.tmp", "vault.slv.v1-backup.json"]
            .iter()
            .enumerate()
            .map(|(at, name)| Candidate {
                path: PathBuf::from(name),
                name: (*name).to_owned(),
                size: 64 * 1024,
                modified_ms: 1_765_300_000_000 - at as i64 * 3_600_000,
            })
            .collect()
    }
    fn check_pass(&self, pass: &str) -> Res<()> {
        if pass == PASSPHRASE {
            Ok(())
        } else {
            Err(Fail::of(FailKind::Passphrase, "Passphrase refused"))
        }
    }
    fn change_passphrase(&self, _: &str, rotate: bool) -> Res<bool> {
        let _open = self.open()?;
        Ok(rotate)
    }
    fn hello_supported(&self) -> bool {
        true
    }
}
