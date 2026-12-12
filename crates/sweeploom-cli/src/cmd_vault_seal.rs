//! How the CLI and MCP seal the session key, and the two vault preferences they read.
//! Windows seals with DPAPI (current user); other systems write a `0600` plain file.

use std::path::PathBuf;
use std::time::Duration;

use sweeploom_platform::UserLocations;
use sweeploom_vault::{Layout, PlainSeal, SessionSeal};
use zeroize::Zeroizing;

/// DPAPI adapter over `sweeploom_oskit::dpapi`.
pub(crate) struct DpapiSeal;

impl SessionSeal for DpapiSeal {
    fn seal(&self, dek: &[u8]) -> sweeploom_vault::Result<Vec<u8>> {
        Ok(sweeploom_oskit::dpapi::protect(dek)?)
    }

    fn open(&self, sealed: &[u8]) -> sweeploom_vault::Result<Zeroizing<Vec<u8>>> {
        Ok(sweeploom_oskit::dpapi::unprotect(sealed)?)
    }

    fn kind(&self) -> &'static str {
        "dpapi"
    }
}

/// The seal this build writes and reads.
pub(crate) fn seal() -> &'static dyn SessionSeal {
    if cfg!(windows) {
        &DpapiSeal
    } else {
        &PlainSeal
    }
}

/// Idle limit from `vault_idle_min` (default 30 minutes; 0 = never).
pub(crate) fn idle() -> Option<Duration> {
    let minutes = prefs()
        .get("vault_idle_min")
        .and_then(serde_json::Value::as_u64)
        .unwrap_or(30);
    (minutes > 0).then(|| Duration::from_secs(minutes.min(24 * 60) * 60))
}

/// `vault_mcp_titles`: whether MCP tools may see item titles (default off).
pub(crate) fn mcp_titles() -> bool {
    if let Some(forced) = *TITLES
        .lock()
        .unwrap_or_else(std::sync::PoisonError::into_inner)
    {
        return forced;
    }
    prefs()
        .get("vault_mcp_titles")
        .and_then(serde_json::Value::as_bool)
        .unwrap_or(false)
}

static TITLES: std::sync::Mutex<Option<bool>> = std::sync::Mutex::new(None);

/// Tests set the titles preference without writing a prefs file.
#[cfg(test)]
pub(crate) fn set_mcp_titles(value: Option<bool>) {
    *TITLES
        .lock()
        .unwrap_or_else(std::sync::PoisonError::into_inner) = value;
}

/// The GUI's prefs file for the real app data; `<root>/prefs.json` for any other layout,
/// so tests and `SWEEPLOOM_APP_DATA` setups never read the person's settings.
fn prefs_path() -> PathBuf {
    let root = Layout::current().root;
    let user = UserLocations::current();
    if root == user.app_data {
        user.app_config.join("prefs.json")
    } else {
        root.join("prefs.json")
    }
}

/// Read leniently: a missing or broken file means defaults.
fn prefs() -> serde_json::Map<String, serde_json::Value> {
    std::fs::read(prefs_path())
        .ok()
        .and_then(|bytes| serde_json::from_slice(&bytes).ok())
        .unwrap_or_default()
}

/// Unlocked folder and key with the idle check; a successful read counts as use.
pub(crate) fn open_session() -> sweeploom_vault::Result<(PathBuf, sweeploom_vault::Dek)> {
    let layout = Layout::current();
    let session = layout
        .load_session_with(seal())?
        .ok_or(sweeploom_vault::Error::Locked)?;
    layout.touch()?;
    Ok(session)
}

/// Write the session after an unlock, with the seal and idle limit of this machine.
pub(crate) fn save_session(
    folder: &std::path::Path,
    dek: &sweeploom_vault::Dek,
) -> sweeploom_vault::Result<()> {
    let layout = Layout::current();
    layout.save_folder(folder)?;
    layout.save_session_with(seal(), folder, dek, idle())
}

/// Serialises tests that point the vault at a temporary app data directory.
#[cfg(test)]
pub(crate) fn env_lock() -> std::sync::MutexGuard<'static, ()> {
    static LOCK: std::sync::Mutex<()> = std::sync::Mutex::new(());
    LOCK.lock()
        .unwrap_or_else(std::sync::PoisonError::into_inner)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn prefs_of_a_test_root_are_read_from_that_root() {
        let _guard = env_lock();
        let root = std::env::temp_dir().join(format!("sweeploom-seal-{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&root);
        std::fs::create_dir_all(&root).unwrap();
        sweeploom_vault::set_app_data_override(Some(root.clone()));
        assert_eq!(idle(), Some(Duration::from_secs(30 * 60)));
        assert!(!mcp_titles());
        std::fs::write(
            root.join("prefs.json"),
            br#"{"vault_idle_min":0,"vault_mcp_titles":true}"#,
        )
        .unwrap();
        assert_eq!(idle(), None);
        assert!(mcp_titles());
        std::fs::write(root.join("prefs.json"), b"not json").unwrap();
        assert_eq!(idle(), Some(Duration::from_secs(30 * 60)));
        sweeploom_vault::set_app_data_override(None);
        let _ = std::fs::remove_dir_all(root);
    }

    #[cfg(windows)]
    #[test]
    fn dpapi_round_trips_and_a_plain_reader_sees_locked() {
        let _guard = env_lock();
        let sealed = DpapiSeal.seal(&[5; 32]).unwrap();
        assert_ne!(sealed.as_slice(), &[5; 32]);
        assert_eq!(DpapiSeal.open(&sealed).unwrap().as_slice(), &[5; 32]);
        let root = std::env::temp_dir().join(format!("sweeploom-dpapi-{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&root);
        std::fs::create_dir_all(&root).unwrap();
        let layout = Layout { root: root.clone() };
        let folder = root.join("vault");
        sweeploom_vault::create_with(&folder, "test-pass-ok", sweeploom_vault::KdfParams::FAST)
            .unwrap();
        let dek = sweeploom_vault::unlock(&folder, "test-pass-ok").unwrap();
        layout
            .save_session_with(&DpapiSeal, &folder, &dek, None)
            .unwrap();
        let text = std::fs::read_to_string(root.join("vault-session.json")).unwrap();
        assert!(text.contains("\"seal\":\"dpapi\""));
        assert!(layout.load_session_with(&PlainSeal).unwrap().is_none());
        let (_, opened) = layout.load_session_with(&DpapiSeal).unwrap().unwrap();
        assert!(sweeploom_vault::items(&folder, &opened).unwrap().is_empty());
        let _ = std::fs::remove_dir_all(root);
    }
}
