//! Vault MCP tools. A token or a new passkey waits for a person on this machine.
//! `confirm=true` is not an argument. The private key is never returned.
//!
//! One call loads the session once. The consent request is bound to that session's data key
//! ([`Pending::bind`]), so only an approval made with the same vault counts, and the secret is read
//! with that same in-memory key and folder: a session file swapped during the wait changes
//! nothing. After the wait the session file is checked only as a gate: locked, or holding another
//! key or folder, and nothing is released.

use std::path::{Path, PathBuf};
use std::time::Duration;

use mcport::ToolError;
use sweeploom_vault::{Category, Dek, Layout, Pending, create_passkey, item, items};
use zeroize::Zeroizing;

use crate::cmd_vault::seal;

/// List vault items: name, kind, category and tags only (titles only when the person allowed them in Settings). No secrets. A locked vault returns locked=true.
#[mcport::tool(read_only)]
pub(crate) fn vault_items() -> Result<String, ToolError> {
    let layout = Layout::current();
    let Some((folder, dek)) = layout.load_session_with(seal::seal()).map_err(tool_err)? else {
        let folder = layout.folder().map_err(tool_err)?;
        return json(&serde_json::json!({
            "locked": true,
            "folder": folder.map(|path| path.display().to_string()),
        }));
    };
    let titles = seal::mcp_titles();
    let rows: Vec<serde_json::Value> = items(&folder, &dek)
        .map_err(tool_err)?
        .into_iter()
        .map(|row| {
            let mut out = serde_json::json!({
                "name": row.name,
                "kind": row.kind,
                "category": row.category,
                "tags": row.tags.unwrap_or_default(),
            });
            if titles && let Some(title) = row.title {
                out["title"] = title.into();
            }
            out
        })
        .collect();
    layout.touch().map_err(tool_err)?;
    json(&serde_json::json!({
        "locked": false,
        "folder": folder.display().to_string(),
        "items": rows,
    }))
}

/// Return one stored API token or password item's password. Blocks until a person approves in the SweepLoom app on this machine. There is no confirm argument. Passkey private keys are never returned.
#[mcport::tool]
pub(crate) fn vault_token(name: String) -> Result<String, ToolError> {
    let (folder, dek) = session()?;
    let (op, field) = secret_field(&folder, &dek, &name)?;
    let detail = format!("reveal {op} {name}");
    approve(Pending::new(op, &name, &detail), &dek)?;
    still_open(&folder, &dek)?;
    let secret = read_secret(&folder, &dek, &name, op, field)?;
    Layout::current().touch().map_err(tool_err)?;
    json(&serde_json::json!({ "name": name, "token": secret.as_str() }))
}

/// Create a P-256 passkey in the vault for a site such as chatgpt.com. Blocks until a person approves on this machine. Returns the public key only. Does not register the passkey with the site.
#[mcport::tool]
pub(crate) fn vault_create_passkey(
    name: String,
    rp_id: String,
    user_name: String,
) -> Result<String, ToolError> {
    check_passkey_args(&name, &rp_id, &user_name)?;
    let (folder, dek) = session()?;
    if items(&folder, &dek)
        .map_err(tool_err)?
        .iter()
        .any(|item| item.name == name)
    {
        return Err(ToolError::new("item already exists"));
    }
    let detail = format!("create passkey {name} for {rp_id} ({user_name})");
    let mut request = Pending::new("passkey", &name, &detail);
    request.rp_id = Some(rp_id.clone());
    request.user_name = Some(user_name.clone());
    approve(request, &dek)?;
    still_open(&folder, &dek)?;
    let created = create_passkey(&folder, &dek, &name, &rp_id, &user_name).map_err(tool_err)?;
    Layout::current().touch().map_err(tool_err)?;
    json(&created)
}

/// The app shows the name, the site and the account in fixed fields: a name or account with a
/// control character, or a site that is not a host name, is refused before anyone is asked.
fn check_passkey_args(name: &str, rp_id: &str, user_name: &str) -> Result<(), ToolError> {
    if name.is_empty() || sweeploom_vault::has_control(name) {
        return Err(ToolError::new(
            "name is required and may not hold control characters",
        ));
    }
    if !sweeploom_vault::valid_host(rp_id)
        || user_name.is_empty()
        || sweeploom_vault::has_control(user_name)
    {
        return Err(ToolError::new(
            "rp_id is a host name such as chatgpt.com, and user_name is required (no control \
             characters)",
        ));
    }
    Ok(())
}

/// Which secret `name` holds: `token` (API token) or `password` (Password item).
fn secret_field(
    folder: &std::path::Path,
    dek: &Dek,
    name: &str,
) -> Result<(&'static str, &'static str), ToolError> {
    kind_of(item(folder, dek, name).map_err(tool_err)?.category, name)
}

fn kind_of(category: Category, name: &str) -> Result<(&'static str, &'static str), ToolError> {
    match category {
        Category::Token => Ok(("token", "secret")),
        Category::Password => Ok(("password", "password")),
        _ => Err(tool_err(sweeploom_vault::Error::NotToken(name.to_owned()))),
    }
}

/// The secret after approval. The item must still be the kind the person approved.
fn read_secret(
    folder: &std::path::Path,
    dek: &Dek,
    name: &str,
    op: &str,
    field: &str,
) -> Result<Zeroizing<String>, ToolError> {
    let found = item(folder, dek, name).map_err(tool_err)?;
    if kind_of(found.category, name)?.0 != op {
        return Err(ToolError::new(
            "the item changed while waiting for approval",
        ));
    }
    found
        .fields
        .iter()
        .find(|one| one.id == field)
        .map(|one| one.value.clone())
        .ok_or_else(|| tool_err(sweeploom_vault::Error::NotToken(name.to_owned())))
}

const LOCKED: &str = "vault is locked; run sweeploom vault unlock";

fn session() -> Result<(PathBuf, Dek), ToolError> {
    Layout::current()
        .load_session_with(seal::seal())
        .map_err(tool_err)?
        .ok_or_else(|| ToolError::new(LOCKED))
}

/// After the wait: the session must still be open, with the key and folder this call holds. Only a
/// gate; nothing read here is used.
fn still_open(folder: &Path, dek: &Dek) -> Result<(), ToolError> {
    let (now_folder, now_dek) = session()?;
    if now_folder == folder && now_dek.same_key(dek) {
        Ok(())
    } else {
        Err(ToolError::new(
            "the vault session changed while waiting for approval; nothing was released",
        ))
    }
}

/// Ask a person through the SweepLoom app about `request`, bound to `dek`. Only the control pipe's
/// answer approves: the request file is a listing for `vault pending`, and no file in the folder
/// is ever read as a decision.
fn approve(mut request: Pending, dek: &Dek) -> Result<(), ToolError> {
    let dir = Layout::current().pending_dir();
    request.bind(dek);
    sweeploom_vault::record(&dir, &request).map_err(tool_err)?;
    eprintln!(
        "sweeploom vault: waiting for approval {} in the SweepLoom app ({})",
        request.id, request.detail
    );
    #[cfg(test)]
    if let Some(channel) = test_channel() {
        return sweeploom_vault::wait(&dir, &request, channel.as_ref(), wait_budget())
            .map_err(tool_err);
    }
    sweeploom_vault::wait(&dir, &request, &crate::control::PipeConsent, wait_budget())
        .map_err(tool_err)
}

/// Tests answer in-process instead of the GUI. Compiled into test builds only.
#[cfg(test)]
type TestChannel = std::sync::Arc<dyn sweeploom_vault::ConsentChannel + Send + Sync>;

#[cfg(test)]
static TEST_CHANNEL: std::sync::Mutex<Option<TestChannel>> = std::sync::Mutex::new(None);

#[cfg(test)]
fn test_channel() -> Option<TestChannel> {
    TEST_CHANNEL
        .lock()
        .unwrap_or_else(std::sync::PoisonError::into_inner)
        .clone()
}

/// Install (or remove) the in-process approver of the tests.
#[cfg(test)]
pub(crate) fn set_test_channel(channel: Option<TestChannel>) {
    *TEST_CHANNEL
        .lock()
        .unwrap_or_else(std::sync::PoisonError::into_inner) = channel;
}

fn wait_budget() -> Duration {
    if let Some(millis) = WAIT_MS
        .lock()
        .unwrap_or_else(std::sync::PoisonError::into_inner)
        .as_ref()
    {
        return Duration::from_millis(*millis);
    }
    std::env::var("SWEEPLOOM_VAULT_WAIT_MS")
        .ok()
        .and_then(|value| value.parse().ok())
        .map(Duration::from_millis)
        .unwrap_or(Duration::from_secs(120))
}

static WAIT_MS: std::sync::Mutex<Option<u64>> = std::sync::Mutex::new(None);

/// Tests shorten the approval wait without writing the process environment.
#[cfg(test)]
pub(crate) fn set_wait_ms(millis: Option<u64>) {
    *WAIT_MS
        .lock()
        .unwrap_or_else(std::sync::PoisonError::into_inner) = millis;
}

fn tool_err(error: sweeploom_vault::Error) -> ToolError {
    ToolError::new(error.to_string())
}

fn json<T: serde::Serialize>(value: &T) -> Result<String, ToolError> {
    serde_json::to_string_pretty(value).map_err(|error| ToolError::new(error.to_string()))
}

#[cfg(test)]
pub(crate) fn env_lock() -> std::sync::MutexGuard<'static, ()> {
    seal::env_lock()
}

#[cfg(test)]
#[path = "mcp_vault_tests.rs"]
mod tests;
