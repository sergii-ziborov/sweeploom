//! Vault MCP tools. A token or a new passkey waits for a person on this machine.
//! `confirm=true` is not an argument. The private key is never returned. After every wait
//! the session is read again, so a lock during the wait wins.

use std::path::PathBuf;
use std::time::Duration;

use mcport::ToolError;
use sweeploom_vault::{Category, Dek, Layout, create_passkey, item, items};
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
    approve(op, &name, &detail)?;
    let (folder, dek) = session()?;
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
    let (folder, dek) = session()?;
    if rp_id.contains("://") || rp_id.is_empty() || user_name.is_empty() {
        return Err(ToolError::new(
            "rp_id is a domain such as chatgpt.com, and user_name is required",
        ));
    }
    if items(&folder, &dek)
        .map_err(tool_err)?
        .iter()
        .any(|item| item.name == name)
    {
        return Err(ToolError::new("item already exists"));
    }
    let detail = format!("create passkey {name} for {rp_id} ({user_name})");
    approve("passkey", &name, &detail)?;
    let (folder, dek) = session()?;
    let created = create_passkey(&folder, &dek, &name, &rp_id, &user_name).map_err(tool_err)?;
    Layout::current().touch().map_err(tool_err)?;
    json(&created)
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

fn session() -> Result<(PathBuf, Dek), ToolError> {
    Layout::current()
        .load_session_with(seal::seal())
        .map_err(tool_err)?
        .ok_or_else(|| ToolError::new("vault is locked; run sweeploom vault unlock"))
}

/// Ask a person through the SweepLoom app. Only the control pipe's answer approves: the request
/// file is a listing for `vault pending`, and no file in the folder is ever read as a decision.
fn approve(op: &str, name: &str, detail: &str) -> Result<(), ToolError> {
    let dir = Layout::current().pending_dir();
    let request = sweeploom_vault::submit(&dir, op, name, detail).map_err(tool_err)?;
    eprintln!(
        "sweeploom vault: waiting for approval {} in the SweepLoom app ({detail})",
        request.id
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
