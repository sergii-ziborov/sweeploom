//! The rule catalog: static text and requirements for every Watch rule (W.3).

use super::types::Family;

#[path = "catalog_text.rs"]
mod text;
use super::catalog_w2 as w2;

/// What a rule needs before it can run.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(crate) struct Needs {
    /// Byte counts, which only an administrator can read.
    pub admin: bool,
    /// Windows only.
    pub windows: bool,
    /// The full edition: the App Store edition cannot see other apps.
    pub full_edition: bool,
}

impl Needs {
    /// Nothing special.
    pub(crate) const NONE: Self = Self {
        admin: false,
        windows: false,
        full_edition: false,
    };
    /// Every Watch rule needs the full edition.
    pub(crate) const FULL: Self = Self {
        full_edition: true,
        ..Self::NONE
    };
    /// Full edition, Windows only.
    pub(crate) const WINDOWS: Self = Self {
        windows: true,
        ..Self::FULL
    };
    /// Full edition and administrator rights.
    pub(crate) const ADMIN: Self = Self {
        admin: true,
        ..Self::FULL
    };
}

/// One catalog entry. In memory an alert points at its `&'static Rule`; on
/// disk it stores `id` and `by_id` maps it back.
#[derive(Debug)]
pub(crate) struct Rule {
    /// Stable id such as `net.beacon`.
    pub id: &'static str,
    /// Network, Apps or Files.
    pub family: Family,
    /// Title template; says only what was observed.
    pub title: &'static str,
    /// Why this matters.
    pub why: &'static str,
    /// Often harmless when.
    pub false_pos: &'static str,
    /// Data source, for the Rules table.
    pub data: &'static str,
    /// Requirements.
    pub needs: Needs,
}

impl PartialEq for Rule {
    fn eq(&self, other: &Self) -> bool {
        self.id == other.id
    }
}

impl Eq for Rule {}

/// Every rule, in catalog order: the first 26 by family, then the five of Watch 2.
pub(crate) static RULES: &[Rule] = &[
    text::NET_LOLBIN,
    text::NET_RAW_IP,
    text::NET_BEACON,
    text::NET_FANOUT,
    text::NET_LISTEN_ANY,
    text::NET_ODD_PORT,
    text::NET_UPLOAD,
    text::NET_TUNNEL,
    text::NET_PROXY,
    text::APP_MASQUERADE,
    text::APP_CHILD_SHELL,
    text::APP_CMDLINE,
    text::APP_TEMP_EXE,
    text::APP_HIDDEN_HOG,
    text::APP_BROWSER_DEBUG,
    text::APP_REMOTE_ACCESS,
    text::APP_EXE_GONE,
    text::FILE_BROWSER_SECRETS,
    text::FILE_SSH_KEYS,
    text::FILE_CLOUD_CREDS,
    text::FILE_PASSWORD_DB,
    text::FILE_WALLET,
    text::FILE_INSTALL_SCRIPT,
    text::FILE_MASS_WRITE,
    text::FILE_AUTOSTART,
    text::FILE_HOSTS,
    w2::APP_SPIKE,
    w2::APP_TREND,
    w2::APP_USB_EXEC,
    w2::FILE_USB_BULK,
    w2::NET_WIFI_DEAUTH,
];

/// Map a stored id back to its rule. Unknown ids (renamed or removed rules) are `None`.
pub(crate) fn by_id(id: &str) -> Option<&'static Rule> {
    RULES.iter().find(|rule| rule.id == id)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn ids_are_unique_and_found_again() {
        assert_eq!(RULES.len(), 31);
        for (at, rule) in RULES.iter().enumerate() {
            assert!(RULES[..at].iter().all(|earlier| earlier.id != rule.id));
            assert_eq!(by_id(rule.id), Some(rule));
            assert!(rule.needs.full_edition, "{}", rule.id);
            let prefix = match rule.family {
                Family::Network => "net.",
                Family::Apps => "app.",
                Family::Files => "file.",
            };
            assert!(rule.id.starts_with(prefix), "{}", rule.id);
            assert!(!rule.why.is_empty() && !rule.false_pos.is_empty() && !rule.data.is_empty());
        }
    }

    #[test]
    fn an_unknown_id_maps_to_nothing() {
        assert!(by_id("no.such.rule").is_none());
    }
}
