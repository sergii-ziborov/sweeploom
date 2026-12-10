//! Sensitive files and who is expected to hold them open (spec W.3).
//!
//! `class` decides from the canonical path alone. `expected` decides from the
//! holder's verified identity, never from its name alone.

use super::places::{Places, file_name, under};

/// Which credential file.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(crate) enum Cred {
    /// `~/.aws/credentials`.
    Aws,
    /// `~/.azure/*token*`.
    Azure,
    /// gcloud credentials.
    Gcloud,
    /// `~/.kube/config`.
    Kube,
    /// `~/.docker/config.json`.
    Docker,
    /// `~/.git-credentials`.
    Git,
    /// `~/.netrc`.
    Netrc,
    /// `~/.npmrc`.
    Npmrc,
}

/// A sensitive class.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(crate) enum Class {
    /// Saved logins or cookies of a browser.
    BrowserStore {
        /// Display name, such as "Chrome".
        browser: &'static str,
        /// A cookie database rather than saved logins.
        cookies: bool,
        /// Path segment of the vendor, for its updaters.
        vendor: &'static str,
    },
    /// An SSH private key.
    SshKey,
    /// Cloud or registry credentials.
    CloudCreds(Cred),
    /// A password database; `own` is SweepLoom's vault.
    PasswordDb {
        /// SweepLoom's own vault file.
        own: bool,
    },
    /// A crypto wallet; `extension` is a browser wallet extension folder.
    Wallet {
        /// A browser extension folder.
        extension: bool,
    },
}

impl Class {
    /// Rule id for a holder outside the map.
    pub(crate) fn rule(self) -> &'static str {
        match self {
            Self::BrowserStore { .. } => "file.browser_secrets",
            Self::SshKey => "file.ssh_keys",
            Self::CloudCreds(_) => "file.cloud_creds",
            Self::PasswordDb { .. } => "file.password_db",
            Self::Wallet { .. } => "file.wallet",
        }
    }

    /// Dedupe target: one stealer reading five Chrome files is one alert.
    pub(crate) fn target(self) -> &'static str {
        match self {
            Self::BrowserStore { browser, .. } => browser,
            Self::SshKey => "ssh keys",
            Self::CloudCreds(_) => "cloud credentials",
            Self::PasswordDb { .. } => "password database",
            Self::Wallet { .. } => "wallet",
        }
    }
}

const WALLET_EXTENSIONS: &[&str] = &[
    "nkbihfbeogaeaoehlefnkodbefgpgknn",
    "bfnaelmomeimhlpmgjnjophhpkkoljpa",
];
/// Folders (consecutive path parts) that hold a Chromium browser's profiles:
/// Windows `...\<vendor>\<product>\User Data`, macOS `Application Support/...`
/// and Linux `~/.config/...`, with their beta, dev and canary channels.
const CHROMIUM: &[(&[&str], &str)] = &[
    (&["google", "chrome"], "Chrome"),
    (&["google", "chrome beta"], "Chrome"),
    (&["google", "chrome dev"], "Chrome"),
    (&["google", "chrome sxs"], "Chrome"),
    (&["google-chrome"], "Chrome"),
    (&["google-chrome-beta"], "Chrome"),
    (&["google-chrome-unstable"], "Chrome"),
    (&["microsoft", "edge"], "Edge"),
    (&["microsoft", "edge beta"], "Edge"),
    (&["microsoft", "edge dev"], "Edge"),
    (&["microsoft", "edge sxs"], "Edge"),
    (&["microsoft edge"], "Edge"),
    (&["microsoft edge beta"], "Edge"),
    (&["microsoft edge dev"], "Edge"),
    (&["microsoft edge canary"], "Edge"),
    (&["microsoft-edge"], "Edge"),
    (&["microsoft-edge-beta"], "Edge"),
    (&["microsoft-edge-dev"], "Edge"),
    (&["bravesoftware", "brave-browser"], "Brave"),
    (&["bravesoftware", "brave-browser-beta"], "Brave"),
    (&["bravesoftware", "brave-browser-nightly"], "Brave"),
    (&["vivaldi"], "Vivaldi"),
    (&["chromium"], "Chromium"),
];
/// Opera keeps its profile in the product folder itself.
const OPERA: &[&[&str]] = &[
    &["opera software", "opera stable"],
    &["opera software", "opera gx stable"],
    &["opera software", "opera next"],
    &["com.operasoftware.opera"],
    &["opera"],
];

fn has_run(parts: &[&str], run: &[&str]) -> bool {
    parts.windows(run.len()).any(|window| window == run)
}

fn browser(parts: &[&str], name: &str) -> Option<Class> {
    let store = |cookies| {
        matches!(
            (cookies, name),
            (true, "cookies") | (false, "login data" | "web data" | "local state")
        )
    };
    let cookies = name == "cookies";
    if !(store(true) || store(false)) {
        if matches!(name, "logins.json" | "key4.db" | "cookies.sqlite")
            && parts.contains(&"firefox")
        {
            let cookies = name == "cookies.sqlite";
            return Some(Class::BrowserStore {
                browser: "Firefox",
                cookies,
                vendor: "mozilla",
            });
        }
        return (name == "cookies.binarycookies").then_some(Class::BrowserStore {
            browser: "Safari",
            cookies: true,
            vendor: "safari",
        });
    }
    // The vendor folder must be above the file's own folders (`Default`, `Network`).
    let above = &parts[..parts.len().saturating_sub(1)];
    if let Some((run, label)) = CHROMIUM.iter().find(|(run, _)| has_run(above, run)) {
        return Some(Class::BrowserStore {
            browser: label,
            cookies,
            vendor: run[0],
        });
    }
    OPERA
        .iter()
        .any(|run| has_run(above, run))
        .then_some(Class::BrowserStore {
            browser: "Opera",
            cookies,
            vendor: "opera software",
        })
}
fn cred(home: &str, path: &str, sep: char, places: &Places) -> Option<Cred> {
    let at = |sub: &str| path == places.join(home, sub);
    let name = file_name(path, sep);
    let in_dir = |sub: &str| under(path, &places.join(home, sub), sep);
    let gcloud = matches!(
        name,
        "credentials.db" | "application_default_credentials.json"
    ) && (in_dir(".config/gcloud")
        || places
            .roaming
            .as_ref()
            .is_some_and(|dir| under(path, &places.join(dir, "gcloud"), sep)));
    Some(match () {
        () if at(".aws/credentials") => Cred::Aws,
        () if in_dir(".azure") && name.contains("token") => Cred::Azure,
        () if gcloud => Cred::Gcloud,
        () if at(".kube/config") => Cred::Kube,
        () if at(".docker/config.json") => Cred::Docker,
        () if at(".git-credentials") => Cred::Git,
        () if at(".netrc") || at("_netrc") => Cred::Netrc,
        () if at(".npmrc") => Cred::Npmrc,
        () => return None,
    })
}

/// The sensitive class of a canonical path, if any.
pub(crate) fn class(path: &str, places: &Places) -> Option<Class> {
    let sep = places.sep();
    let parts: Vec<&str> = path.split(sep).collect();
    let name = file_name(path, sep);
    if parts.iter().any(|part| WALLET_EXTENSIONS.contains(part)) {
        return Some(Class::Wallet { extension: true });
    }
    let electrum = parts.windows(2).any(|pair| pair == ["electrum", "wallets"]);
    if name == "wallet.dat" || electrum || parts.contains(&"exodus.wallet") {
        return Some(Class::Wallet { extension: false });
    }
    if name == "vault.slv.json" {
        return Some(Class::PasswordDb { own: true });
    }
    let bitwarden = name == "data.json" && parts.contains(&"bitwarden");
    let db_ext = [".kdbx", ".psafe3", ".1pux"]
        .iter()
        .any(|ext| name.ends_with(ext));
    if db_ext || bitwarden || parts.iter().any(|part| part.ends_with(".opvault")) {
        return Some(Class::PasswordDb { own: false });
    }
    let home = &places.home;
    if under(path, &places.join(home, ".ssh"), sep) && ssh_private(name) {
        return Some(Class::SshKey);
    }
    if let Some(cred) = cred(home, path, sep, places) {
        return Some(Class::CloudCreds(cred));
    }
    browser(&parts, name)
}

fn ssh_private(name: &str) -> bool {
    !name.ends_with(".pub")
        && (name.starts_with("id_")
            || [".pem", ".key", ".ppk"]
                .iter()
                .any(|ext| name.ends_with(ext)))
}

#[path = "readers_expect.rs"]
mod expect;

pub(crate) use expect::{expected, interpreter, package_code};

#[cfg(test)]
#[path = "readers_tests.rs"]
mod tests;
