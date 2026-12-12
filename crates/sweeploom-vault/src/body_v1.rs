//! Version 1 body: `{"items":[Record...]}`. This build only reads it (and converts it to
//! version 2 items in memory). Tests also use it as "the old reader".

use serde::ser::SerializeStruct;
use serde::{Deserialize, Serialize, Serializer};

#[derive(Serialize, Deserialize, Default)]
pub(crate) struct Records {
    pub(crate) items: Vec<Record>,
}

#[derive(Deserialize)]
#[serde(from = "WireRecord")]
pub(crate) struct Record {
    pub(crate) name: String,
    pub(crate) token: Option<String>,
    pub(crate) passkey: Option<StoredPasskey>,
    /// Username and password pair. Absent on older files and on other kinds.
    pub(crate) login: Option<StoredLogin>,
}

/// What a login record carried in the `passkey` slot on disk, so that a SweepLoom that
/// predates logins refused the vault instead of rewriting it without `login` data.
const LOGIN_GUARD: &str = "login-needs-newer-sweeploom";

#[derive(Deserialize)]
struct WireRecord {
    name: String,
    token: Option<String>,
    #[serde(default)]
    passkey: Option<Slot>,
    #[serde(default)]
    login: Option<StoredLogin>,
}

#[derive(Deserialize)]
#[serde(untagged)]
enum Slot {
    Key(StoredPasskey),
    Guard(#[allow(dead_code)] String),
}

impl From<WireRecord> for Record {
    fn from(wire: WireRecord) -> Self {
        Self {
            name: wire.name,
            token: wire.token,
            passkey: match wire.passkey {
                Some(Slot::Key(key)) => Some(key),
                _ => None,
            },
            login: wire.login,
        }
    }
}

impl Serialize for Record {
    fn serialize<S: Serializer>(&self, serializer: S) -> std::result::Result<S::Ok, S::Error> {
        let mut out = serializer.serialize_struct("Record", 4)?;
        out.serialize_field("name", &self.name)?;
        out.serialize_field("token", &self.token)?;
        if self.login.is_some() {
            out.serialize_field("passkey", LOGIN_GUARD)?;
            out.serialize_field("login", &self.login)?;
        } else {
            out.serialize_field("passkey", &self.passkey)?;
        }
        out.end()
    }
}

/// Stored login. `targets` are match rules, `sequence` is the typing recipe.
#[derive(Serialize, Deserialize)]
pub(crate) struct StoredLogin {
    pub(crate) username: String,
    pub(crate) password: String,
    #[serde(default)]
    pub(crate) targets: Vec<String>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub(crate) sequence: Option<String>,
}

/// A software passkey with its private key. Version 2 keeps this shape.
#[derive(Clone, Serialize, Deserialize)]
pub(crate) struct StoredPasskey {
    pub(crate) rp_id: String,
    pub(crate) user_name: String,
    pub(crate) user_handle: String,
    pub(crate) credential_id: String,
    pub(crate) public_cose: String,
    pub(crate) private_pkcs8: String,
}

impl std::fmt::Debug for StoredLogin {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.debug_struct("StoredLogin")
            .field("password", &"<redacted>")
            .finish_non_exhaustive()
    }
}

impl Drop for StoredLogin {
    fn drop(&mut self) {
        zeroize::Zeroize::zeroize(&mut self.password);
    }
}

impl Drop for StoredPasskey {
    fn drop(&mut self) {
        zeroize::Zeroize::zeroize(&mut self.private_pkcs8);
    }
}
