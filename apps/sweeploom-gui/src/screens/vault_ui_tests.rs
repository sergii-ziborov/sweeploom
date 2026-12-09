//! Drives the Vault screen jobs with the fast KDF. The passkey sheet is not opened.

use std::path::{Path, PathBuf};
use std::time::{Duration, Instant};

use sweeploom_vault::{
    KdfParams, Layout, PrfOverride, create_with, set_app_data_override, set_prf_override,
};

use super::VaultScreen;

const SECRET: &str = "gui-secret-value";
const BODY: &str = "gui-pin-body";
const LOGIN_PASSWORD: &str = "gui-login-password";

struct Clean(PathBuf);

impl Drop for Clean {
    fn drop(&mut self) {
        set_prf_override(None);
        set_app_data_override(None);
        let _ = std::fs::remove_dir_all(&self.0);
    }
}

#[test]
fn screen_opens_stores_syncs_and_binds_passkey() {
    let root = std::env::temp_dir().join(format!("sweeploom-gui-vault-{}", std::process::id()));
    let _clean = Clean(root.clone());
    let _ = std::fs::remove_dir_all(&root);
    std::fs::create_dir_all(root.join("repo").join("notes")).unwrap();
    std::fs::write(
        root.join("repo").join("notes").join("plan.txt"),
        BODY.as_bytes(),
    )
    .unwrap();
    let folder = root.join("vault");
    set_app_data_override(Some(root.clone()));
    create_with(&folder, "test-pass-ok", KdfParams::FAST).unwrap();

    let mut screen = VaultScreen::default();
    screen.folder = folder.display().to_string();
    screen.passphrase = "test-pass-ok".to_owned();
    screen.unlock();
    wait(&mut screen);
    assert!(
        screen.error.is_none(),
        "{}",
        screen.error.as_deref().unwrap_or("")
    );
    assert!(screen.unlocked);
    assert!(screen.passphrase.is_empty());

    store_pin_sync(&mut screen, &root, &folder);
    login_flow(&mut screen, &folder);
    bind_and_reopen(&mut screen, &root);
}

fn store_pin_sync(screen: &mut VaultScreen, root: &Path, folder: &Path) {
    screen.token_name = "openai".to_owned();
    screen.token_secret = SECRET.to_owned();
    screen.store_token();
    wait(screen);
    assert!(
        screen.error.is_none(),
        "{}",
        screen.error.as_deref().unwrap_or("")
    );
    assert!(screen.token_secret.is_empty());
    assert!(screen.items.iter().any(|row| row == "openai  token"));
    assert_hidden(screen, folder);

    screen.pin_name = "work".to_owned();
    screen.pin_repo = root.join("repo").display().to_string();
    screen.pin_paths = "notes/plan.txt".to_owned();
    screen.pin();
    wait(screen);
    assert!(
        screen.error.is_none(),
        "{}",
        screen.error.as_deref().unwrap_or("")
    );
    assert!(screen.pins.iter().any(|row| row.contains("work")));

    screen.sync();
    wait(screen);
    assert!(
        screen.error.is_none(),
        "{}",
        screen.error.as_deref().unwrap_or("")
    );
    assert!(screen.note.contains("push") || screen.note.contains("same"));
    assert!(!screen.note.contains(BODY));
    assert_hidden(screen, folder);
    let idx = std::fs::read(folder.join("snap.idx")).unwrap();
    assert!(!idx.windows(BODY.len()).any(|part| part == BODY.as_bytes()));
}

fn ok(screen: &VaultScreen) {
    assert!(
        screen.error.is_none(),
        "{}",
        screen.error.as_deref().unwrap_or("")
    );
}

fn login_flow(screen: &mut VaultScreen, folder: &Path) {
    let form = &mut screen.logins.form;
    form.name = "work-vpn".to_owned();
    form.username = "me".to_owned();
    form.password = LOGIN_PASSWORD.to_owned();
    form.used_in = "app:FortiClient.exe, site:vpn.example.com".to_owned();
    form.press_enter = true;
    screen.save_login();
    wait(screen);
    ok(screen);
    assert!(screen.logins.form.name.is_empty() && screen.logins.form.password.is_empty());
    let view = screen.logins.views[0].clone();
    assert_eq!(view.targets.len(), 2);
    assert_eq!(
        view.sequence.as_deref(),
        Some(super::logins::ENTER_SEQUENCE)
    );
    assert!(!screen.items.iter().any(|row| row.contains("work-vpn")));
    assert!(!screen.note.contains(LOGIN_PASSWORD));

    // Editing with an empty password keeps the stored one.
    screen.edit_login(&view);
    assert!(screen.logins.form.password.is_empty());
    screen.logins.form.username = "me2".to_owned();
    screen.save_login();
    wait(screen);
    ok(screen);
    let (dir, dek) = Layout::current().load_session().unwrap().unwrap();
    let stored = sweeploom_vault::login(&dir, &dek, "work-vpn").unwrap();
    assert_eq!(stored.username, "me2");
    assert_eq!(stored.password.as_str(), LOGIN_PASSWORD);
    let raw = std::fs::read(folder.join("vault.slv.json")).unwrap();
    assert!(
        !raw.windows(LOGIN_PASSWORD.len())
            .any(|part| part == LOGIN_PASSWORD.as_bytes())
    );
    assert!(sweeploom_vault::token(&dir, &dek, "work-vpn").is_err());

    screen.remove_item("work-vpn");
    wait(screen);
    ok(screen);
    assert!(screen.logins.views.is_empty());
}
fn bind_and_reopen(screen: &mut VaultScreen, root: &Path) {
    set_prf_override(Some(PrfOverride {
        credential_id: b"cred-gui".to_vec(),
        output: [9_u8; 32],
    }));
    screen.bind_passkey();
    wait(screen);
    assert!(
        screen.error.is_none(),
        "{}",
        screen.error.as_deref().unwrap_or("")
    );
    assert!(screen.note.contains("Passkey unlock stored"));
    assert!(!root.join("prf-cache").exists());
    let raw = std::fs::read_to_string(root.join("vault").join("vault.slv.json")).unwrap();
    assert!(raw.contains(sweeploom_vault::UNLOCK_RP));
    assert!(!raw.contains(&"09".repeat(32)));
    assert!(!raw.contains(SECRET));

    screen.lock();
    assert!(!screen.unlocked);
    screen.unlock_passkey();
    wait(screen);
    assert!(
        screen.error.is_none(),
        "{}",
        screen.error.as_deref().unwrap_or("")
    );
    assert!(screen.unlocked);
    assert!(screen.note.contains("Vault unlocked with passkey"));
    assert!(screen.items.iter().any(|row| row == "openai  token"));
    assert!(!screen.note.contains(SECRET));
}

fn assert_hidden(screen: &VaultScreen, folder: &Path) {
    assert!(!screen.note.contains(SECRET));
    assert!(!screen.items.iter().any(|row| row.contains(SECRET)));
    assert!(
        screen
            .error
            .as_deref()
            .is_none_or(|error| !error.contains(SECRET))
    );
    let raw = std::fs::read(folder.join("vault.slv.json")).unwrap();
    assert!(
        !raw.windows(SECRET.len())
            .any(|part| part == SECRET.as_bytes())
    );
}

fn wait(screen: &mut VaultScreen) {
    let start = Instant::now();
    loop {
        let _ = screen.poll();
        if !screen.busy() {
            return;
        }
        if start.elapsed() > Duration::from_secs(15) {
            panic!("vault job timed out");
        }
        std::thread::sleep(Duration::from_millis(15));
    }
}
