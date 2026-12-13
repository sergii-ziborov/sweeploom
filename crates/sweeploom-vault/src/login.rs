//! Login items: a username and password, match rules and a typing recipe.
//! The password leaves this module only through [`login`].

use std::path::Path;

use serde::Serialize;
use zeroize::Zeroizing;

use crate::files;
use crate::items::{Category, FieldKind, Item};
use crate::items_ops::util;
use crate::store::body;
use crate::store::body_v2::{Entry, blank};
use crate::store::{self, Dek};
use crate::{Error, Result};

const MAX_TARGETS: usize = 32;
const MAX_TEXT: usize = 200;

/// Fields for a new or replaced login.
pub struct LoginInput {
    /// Account name typed first. May be empty.
    pub username: String,
    /// Secret. Must not be empty.
    pub password: Zeroizing<String>,
    /// Match rules such as `app:FortiClient.exe` or `site:github.com`.
    pub targets: Vec<String>,
    /// Typing recipe. `None` means the default username, Tab, password.
    pub sequence: Option<String>,
}

impl std::fmt::Debug for LoginInput {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.debug_struct("LoginInput")
            .field("username", &self.username)
            .field("password", &"<redacted>")
            .field("targets", &self.targets)
            .field("sequence", &self.sequence)
            .finish()
    }
}

/// One stored login with its password.
#[derive(Clone)]
pub struct Login {
    /// Item name.
    pub name: String,
    /// Account name.
    pub username: String,
    /// Secret.
    pub password: Zeroizing<String>,
    /// Match rules.
    pub targets: Vec<String>,
    /// Typing recipe, when not the default.
    pub sequence: Option<String>,
}

impl std::fmt::Debug for Login {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.debug_struct("Login")
            .field("name", &self.name)
            .field("username", &self.username)
            .field("password", &"<redacted>")
            .field("targets", &self.targets)
            .field("sequence", &self.sequence)
            .finish()
    }
}

/// A login without its password.
#[derive(Clone, Debug, PartialEq, Eq, Serialize)]
pub struct LoginView {
    /// Item name.
    pub name: String,
    /// Account name.
    pub username: String,
    /// Match rules.
    pub targets: Vec<String>,
    /// Typing recipe, when not the default.
    pub sequence: Option<String>,
}

/// Store a login under `name`. `replace` overwrites an existing login in place and keeps
/// its other fields.
pub fn put_login(
    folder: &Path,
    dek: &Dek,
    name: &str,
    input: &LoginInput,
    replace: bool,
) -> Result<()> {
    body::check_name(name)?;
    if input.password.is_empty() {
        return Err(Error::Bad("password is empty".to_owned()));
    }
    let targets = clean_targets(&input.targets)?;
    let sequence = clean_sequence(input.sequence.as_deref())?;
    let now = files::now_ms();
    store::mutate(folder, dek, |entries| {
        store::free_trashed_name(entries, name);
        let at = match entries.iter().position(|entry| entry.item.name == name) {
            None => {
                entries.push(Entry {
                    item: blank(name, name, Category::Login, now),
                    passkey: None,
                });
                entries.len() - 1
            }
            Some(_) if !replace => return Err(Error::Exists),
            Some(at) if entries[at].item.category != Category::Login => {
                return Err(Error::NotLogin(name.to_owned()));
            }
            Some(at) => at,
        };
        let item = &mut entries[at].item;
        let old = util::main_secret(item);
        util::set_value(
            item,
            "username",
            "Username",
            FieldKind::Text,
            &input.username,
        );
        util::set_value(
            item,
            "password",
            "Password",
            FieldKind::Secret,
            &input.password,
        );
        util::note_secret_change(item, old.as_deref().map(String::as_str), now);
        item.targets = targets;
        item.sequence = sequence;
        item.modified_ms = now;
        Ok(())
    })
    .map(|_| ())
}

/// One login with its password.
pub fn login(folder: &Path, dek: &Dek, name: &str) -> Result<Login> {
    let item = login_item(folder, dek, name)?;
    Ok(Login {
        name: name.to_owned(),
        username: util::value(&item, "username")
            .unwrap_or_default()
            .to_owned(),
        password: Zeroizing::new(
            util::value(&item, "password")
                .unwrap_or_default()
                .to_owned(),
        ),
        targets: item.targets.clone(),
        sequence: item.sequence.clone(),
    })
}

/// Every login, no passwords, in vault order. Trashed logins are left out.
pub fn logins(folder: &Path, dek: &Dek) -> Result<Vec<LoginView>> {
    Ok(store::load(folder, dek)?
        .into_iter()
        .filter(|entry| entry.item.category == Category::Login && entry.item.trashed_ms.is_none())
        .map(|entry| LoginView {
            username: util::value(&entry.item, "username")
                .unwrap_or_default()
                .to_owned(),
            name: entry.item.name.clone(),
            targets: entry.item.targets.clone(),
            sequence: entry.item.sequence.clone(),
        })
        .collect())
}

/// Add one match rule. `false` when the rule was already there.
pub fn add_login_target(folder: &Path, dek: &Dek, name: &str, target: &str) -> Result<bool> {
    let target = clean_target(target)?;
    let mut added = false;
    if has_target(&login_item(folder, dek, name)?.targets, &target) {
        return Ok(false);
    }
    store::mutate(folder, dek, |entries| {
        let item = entries
            .iter_mut()
            .map(|entry| &mut entry.item)
            .find(|item| {
                item.name == name && item.category == Category::Login && item.trashed_ms.is_none()
            })
            .ok_or_else(|| Error::Unknown(name.to_owned()))?;
        if !has_target(&item.targets, &target) {
            if item.targets.len() >= MAX_TARGETS {
                return Err(Error::Bad(format!("at most {MAX_TARGETS} targets")));
            }
            item.targets.push(target);
            item.modified_ms = files::now_ms();
            added = true;
        }
        Ok(())
    })?;
    Ok(added)
}

/// Move an item of any kind to the trash. Items trashed more than 30 days ago are purged.
pub fn remove_item(folder: &Path, dek: &Dek, name: &str) -> Result<()> {
    const MONTH_MS: i64 = 30 * 24 * 3600 * 1000;
    let now = files::now_ms();
    store::mutate(folder, dek, |entries| {
        let item = entries
            .iter_mut()
            .map(|entry| &mut entry.item)
            .find(|item| item.name == name && item.trashed_ms.is_none())
            .ok_or_else(|| Error::Unknown(name.to_owned()))?;
        item.trashed_ms = Some(now);
        entries.retain(|entry| {
            entry
                .item
                .trashed_ms
                .is_none_or(|at| now.saturating_sub(at) <= MONTH_MS)
        });
        Ok(())
    })
    .map(|_| ())
}

fn login_item(folder: &Path, dek: &Dek, name: &str) -> Result<Item> {
    let entry = store::live(store::load(folder, dek)?, name)?;
    if entry.item.category != Category::Login {
        return Err(Error::NotLogin(name.to_owned()));
    }
    Ok(entry.item)
}

fn has_target(list: &[String], target: &str) -> bool {
    let lower = target.to_lowercase();
    list.iter().any(|item| item.to_lowercase() == lower)
}

fn clean_target(raw: &str) -> Result<String> {
    let text = raw.trim();
    if text.is_empty() {
        return Err(Error::Bad("target is empty".to_owned()));
    }
    if text.chars().count() > MAX_TEXT {
        return Err(Error::Bad(format!("target is over {MAX_TEXT} characters")));
    }
    Ok(text.to_owned())
}

pub(crate) fn clean_targets(raw: &[String]) -> Result<Vec<String>> {
    let mut out: Vec<String> = Vec::new();
    for item in raw.iter().filter(|item| !item.trim().is_empty()) {
        let item = clean_target(item)?;
        if !has_target(&out, &item) {
            out.push(item);
        }
    }
    if out.len() > MAX_TARGETS {
        return Err(Error::Bad(format!("at most {MAX_TARGETS} targets")));
    }
    Ok(out)
}

pub(crate) fn clean_sequence(raw: Option<&str>) -> Result<Option<String>> {
    let text = raw.map(str::trim).unwrap_or_default();
    if text.chars().count() > MAX_TEXT {
        return Err(Error::Bad(format!(
            "sequence is over {MAX_TEXT} characters"
        )));
    }
    Ok((!text.is_empty()).then(|| text.to_owned()))
}

#[cfg(test)]
#[path = "login_tests.rs"]
mod login_tests;
