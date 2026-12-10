use super::*;
use crate::watch::places::canon_str;

fn of(path: &str) -> Option<Class> {
    let places = Places::demo();
    class(
        &canon_str(&crate::watch::fixtures::demo(path), true),
        &places,
    )
}

#[test]
fn browser_stores_are_named_by_browser_and_kind() {
    let chrome = of(r"%L%\Google\Chrome\User Data\Default\Login Data");
    assert_eq!(
        chrome,
        Some(Class::BrowserStore {
            browser: "Chrome",
            cookies: false,
            vendor: "google"
        })
    );
    let edge = of(r"%L%\Microsoft\Edge\User Data\Profile 1\Network\Cookies");
    assert!(matches!(
        edge,
        Some(Class::BrowserStore {
            browser: "Edge",
            cookies: true,
            ..
        })
    ));
    let firefox = of(r"%R%\Mozilla\Firefox\Profiles\abc.default\logins.json");
    assert!(matches!(
        firefox,
        Some(Class::BrowserStore {
            browser: "Firefox",
            ..
        })
    ));
    let opera = of(r"%R%\Opera Software\Opera Stable\Login Data");
    assert!(matches!(
        opera,
        Some(Class::BrowserStore {
            browser: "Opera",
            ..
        })
    ));
    assert_eq!(of(r"%L%\Google\Chrome\User Data\Default\History"), None);
    assert_eq!(of(r"~\Documents\Login Data"), None);
}

fn on(path: &str) -> Option<&'static str> {
    let path = path.to_lowercase();
    let parts: Vec<&str> = path.split('/').collect();
    match browser(&parts, parts.last().copied().unwrap_or("")) {
        Some(Class::BrowserStore { browser, .. }) => Some(browser),
        _ => None,
    }
}

#[test]
fn browser_stores_are_found_on_macos_and_linux_and_in_every_channel() {
    for (path, want) in [
        (
            "/Users/a/Library/Application Support/Google/Chrome/Default/Login Data",
            "Chrome",
        ),
        ("/home/a/.config/google-chrome/Default/Cookies", "Chrome"),
        (
            "/home/a/.config/google-chrome-beta/Default/Cookies",
            "Chrome",
        ),
        ("/home/a/.config/chromium/Default/Login Data", "Chromium"),
        ("/home/a/.config/microsoft-edge/Default/Web Data", "Edge"),
        (
            "/Users/a/Library/Application Support/Microsoft Edge/Default/Cookies",
            "Edge",
        ),
        (
            "/Users/a/Library/Application Support/BraveSoftware/Brave-Browser/Default/Login Data",
            "Brave",
        ),
        (
            "C:/Users/a/AppData/Local/Google/Chrome Beta/User Data/Default/Login Data",
            "Chrome",
        ),
        (
            "C:/Users/a/AppData/Local/Google/Chrome SxS/User Data/Default/Cookies",
            "Chrome",
        ),
        (
            "C:/Users/a/AppData/Local/Microsoft/Edge Dev/User Data/Default/Cookies",
            "Edge",
        ),
        (
            "C:/Users/a/AppData/Roaming/Opera Software/Opera GX Stable/Login Data",
            "Opera",
        ),
    ] {
        assert_eq!(on(path), Some(want), "{path}");
    }
    assert_eq!(on("/home/a/.config/code/Cookies"), None);
    assert_eq!(on("/home/a/Documents/Login Data"), None);
}

#[test]
fn ssh_keys_are_private_keys_in_dot_ssh_only() {
    assert_eq!(of(r"~\.ssh\id_ed25519"), Some(Class::SshKey));
    assert_eq!(of(r"~\.ssh\deploy.pem"), Some(Class::SshKey));
    assert_eq!(of(r"~\.ssh\id_ed25519.pub"), None);
    assert_eq!(of(r"~\.ssh\known_hosts"), None);
    assert_eq!(of(r"~\backup\id_rsa"), None);
}

#[test]
fn cloud_credentials_are_known_files_under_home() {
    assert_eq!(
        of(r"~\.aws\credentials"),
        Some(Class::CloudCreds(Cred::Aws))
    );
    assert_eq!(of(r"~\.kube\config"), Some(Class::CloudCreds(Cred::Kube)));
    assert_eq!(of(r"~\.npmrc"), Some(Class::CloudCreds(Cred::Npmrc)));
    assert_eq!(
        of(r"~\.git-credentials"),
        Some(Class::CloudCreds(Cred::Git))
    );
    assert_eq!(
        of(r"%R%\gcloud\credentials.db"),
        Some(Class::CloudCreds(Cred::Gcloud))
    );
    assert_eq!(
        of(r"~\.azure\msal_token_cache.json"),
        Some(Class::CloudCreds(Cred::Azure))
    );
    assert_eq!(of(r"~\.aws\config"), None);
    assert_eq!(of(r"~\src\app\.npmrc"), None);
}

#[test]
fn password_databases_and_wallets() {
    assert_eq!(
        of(r"~\Documents\vault.kdbx"),
        Some(Class::PasswordDb { own: false })
    );
    assert_eq!(
        of(r"%R%\SweepLoom\vault.slv.json"),
        Some(Class::PasswordDb { own: true })
    );
    assert_eq!(
        of(r"%R%\Bitcoin\wallet.dat"),
        Some(Class::Wallet { extension: false })
    );
    assert_eq!(
        of(r"%R%\Electrum\wallets\default_wallet"),
        Some(Class::Wallet { extension: false })
    );
    let metamask = of(
        r"%L%\Google\Chrome\User Data\Default\Local Extension Settings\nkbihfbeogaeaoehlefnkodbefgpgknn\000003.log",
    );
    assert_eq!(metamask, Some(Class::Wallet { extension: true }));
}

#[test]
fn every_class_maps_to_a_file_rule() {
    for class in [
        Class::BrowserStore {
            browser: "Chrome",
            cookies: false,
            vendor: "google",
        },
        Class::SshKey,
        Class::CloudCreds(Cred::Aws),
        Class::PasswordDb { own: true },
        Class::Wallet { extension: false },
    ] {
        let rule = crate::watch::catalog::by_id(class.rule()).expect("catalog rule");
        assert_eq!(rule.family, crate::watch::Family::Files);
        assert!(!class.target().is_empty());
    }
}
