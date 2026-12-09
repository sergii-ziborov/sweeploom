//! Login items: a username and password, match rules and a typing recipe.
//! The password leaves this module only through [`login`].

use std::path::Path;

use serde::Serialize;
use zeroize::Zeroizing;

use crate::store::body::{self, Record, StoredLogin};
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

/// Store a login under `name`. `replace` overwrites an existing login in place.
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
    let stored = StoredLogin {
        username: input.username.clone(),
        password: input.password.to_string(),
        targets: clean_targets(&input.targets)?,
        sequence: clean_sequence(input.sequence.as_deref())?,
    };
    store::mutate(folder, dek, |records| {
        match records.iter_mut().find(|item| item.name == name) {
            None => records.push(Record {
                name: name.to_owned(),
                token: None,
                passkey: None,
                login: Some(stored),
            }),
            Some(_) if !replace => return Err(Error::Exists),
            Some(item) if item.login.is_none() => {
                return Err(Error::NotLogin(name.to_owned()));
            }
            Some(item) => item.login = Some(stored),
        }
        Ok(())
    })
}

/// One login with its password.
pub fn login(folder: &Path, dek: &Dek, name: &str) -> Result<Login> {
    let stored = stored_login(folder, dek, name)?;
    Ok(Login {
        name: name.to_owned(),
        username: stored.username,
        password: Zeroizing::new(stored.password),
        targets: stored.targets,
        sequence: stored.sequence,
    })
}

/// Every login, no passwords, in vault order.
pub fn logins(folder: &Path, dek: &Dek) -> Result<Vec<LoginView>> {
    Ok(store::load(folder, dek)?
        .items
        .into_iter()
        .filter_map(|item| {
            let stored = item.login?;
            Some(LoginView {
                name: item.name,
                username: stored.username,
                targets: stored.targets,
                sequence: stored.sequence,
            })
        })
        .collect())
}

/// Add one match rule. `false` when the rule was already there.
pub fn add_login_target(folder: &Path, dek: &Dek, name: &str, target: &str) -> Result<bool> {
    let target = clean_target(target)?;
    let mut added = false;
    if has_target(&stored_login(folder, dek, name)?.targets, &target) {
        return Ok(false);
    }
    store::mutate(folder, dek, |records| {
        let stored = records
            .iter_mut()
            .find(|item| item.name == name)
            .and_then(|item| item.login.as_mut())
            .ok_or_else(|| Error::Unknown(name.to_owned()))?;
        if !has_target(&stored.targets, &target) {
            if stored.targets.len() >= MAX_TARGETS {
                return Err(Error::Bad(format!("at most {MAX_TARGETS} targets")));
            }
            stored.targets.push(target);
            added = true;
        }
        Ok(())
    })?;
    Ok(added)
}

/// Delete an item of any kind.
pub fn remove_item(folder: &Path, dek: &Dek, name: &str) -> Result<()> {
    store::mutate(folder, dek, |records| {
        let before = records.len();
        records.retain(|item| item.name != name);
        if records.len() == before {
            Err(Error::Unknown(name.to_owned()))
        } else {
            Ok(())
        }
    })
}

fn stored_login(folder: &Path, dek: &Dek, name: &str) -> Result<StoredLogin> {
    let item = store::load(folder, dek)?
        .items
        .into_iter()
        .find(|item| item.name == name)
        .ok_or_else(|| Error::Unknown(name.to_owned()))?;
    item.login.ok_or_else(|| Error::NotLogin(name.to_owned()))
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

fn clean_targets(raw: &[String]) -> Result<Vec<String>> {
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

fn clean_sequence(raw: Option<&str>) -> Result<Option<String>> {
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
