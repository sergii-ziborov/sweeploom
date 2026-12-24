//! Plain data the Vault screen and its workers pass around, and the one place where a vault error
//! becomes a sentence (`message`). Errors never carry a secret; serde text of decrypted data never
//! reaches here (G.2).

use std::path::PathBuf;
use std::time::Duration;

use sweeploom_oskit::hello::HelloError;
use sweeploom_vault::Error;

/// What a vault folder holds.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(crate) enum Probe {
    /// The vault file is there.
    Present,
    /// The folder is reachable, the file is not.
    NoFile,
    /// The folder is not reachable (the drive is absent).
    Missing,
}

/// Why something failed, as far as the screen cares.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(crate) enum FailKind {
    /// Wrong passphrase.
    Passphrase,
    /// Saved by a newer SweepLoom.
    Newer,
    /// The file did not parse.
    Damaged,
    /// The vault file or its folder disappeared.
    Missing,
    /// Changed elsewhere; nothing was written.
    Changed,
    /// Another SweepLoom process holds the write lock.
    Busy,
    /// No valid session.
    Locked,
    /// The person closed a prompt.
    Cancelled,
    /// Windows Hello was reset on this PC.
    HelloReset,
    /// Anything else.
    Other,
}

/// A failure with a sentence that is safe to show.
#[derive(Clone, Debug, PartialEq, Eq)]
pub(crate) struct Fail {
    /// Class.
    pub kind: FailKind,
    /// Sentence.
    pub text: String,
}

/// Result of a vault call.
pub(crate) type Res<T> = Result<T, Fail>;

impl Fail {
    /// A failure of class `Other`.
    pub(crate) fn other(text: &str) -> Self {
        Self {
            kind: FailKind::Other,
            text: text.to_owned(),
        }
    }

    /// A failure of class `kind`.
    pub(crate) fn of(kind: FailKind, text: &str) -> Self {
        Self {
            kind,
            text: text.to_owned(),
        }
    }
}

/// The sentence for a vault error. Raw OS text is not shown on the screen.
#[must_use]
pub(crate) fn message(error: &Error) -> Fail {
    let (kind, text) = match error {
        Error::Passphrase => (FailKind::Passphrase, "Passphrase refused".to_owned()),
        Error::Newer => (FailKind::Newer, error.to_string()),
        Error::Changed => (FailKind::Changed, error.to_string()),
        Error::Busy => (FailKind::Busy, error.to_string()),
        Error::Locked | Error::Expired => (FailKind::Locked, "The vault is locked.".to_owned()),
        Error::Missing => (
            FailKind::Missing,
            "The vault file was not found.".to_owned(),
        ),
        Error::BodyFormat { line, column } => (
            FailKind::Damaged,
            format!("The vault body has an unexpected format (line {line}, column {column})."),
        ),
        Error::Bad(_) => (
            FailKind::Damaged,
            "The vault file could not be read.".to_owned(),
        ),
        Error::Io(_) => (
            FailKind::Other,
            "The vault folder could not be read or written.".to_owned(),
        ),
        Error::Unknown(_) | Error::Exists => {
            (FailKind::Other, "That item is not there.".to_owned())
        }
        Error::Denied => (FailKind::Other, "Approval denied.".to_owned()),
        Error::Timeout => (FailKind::Other, "Approval timed out.".to_owned()),
        Error::NotToken(_) | Error::NotLogin(_) | Error::NotPasskey(_) => {
            (FailKind::Other, "That item has another type.".to_owned())
        }
    };
    Fail { kind, text }
}

impl From<Error> for Fail {
    fn from(error: Error) -> Self {
        message(&error)
    }
}

impl From<HelloError> for Fail {
    fn from(error: HelloError) -> Self {
        match error {
            HelloError::Cancelled => Self::of(FailKind::Cancelled, "Windows Hello was cancelled."),
            HelloError::NotFound => Self::of(
                FailKind::HelloReset,
                "Windows Hello was reset on this PC. Unlock with the passphrase, then set up Windows Hello again.",
            ),
            HelloError::Unsupported => Self::of(
                FailKind::Other,
                "Windows Hello is not available on this PC.",
            ),
            HelloError::Failed(_) => Self::of(FailKind::Other, "Windows Hello did not work."),
        }
    }
}

/// An open session.
#[derive(Clone, Debug, PartialEq, Eq)]
pub(crate) struct SessionState {
    /// The vault folder.
    pub folder: PathBuf,
    /// Idle time left; `None` when there is no limit.
    pub locks_in: Option<Duration>,
}

/// A file that may hold a vault.
#[derive(Clone, Debug, PartialEq, Eq)]
pub(crate) struct Candidate {
    /// Full path.
    pub path: PathBuf,
    /// File name.
    pub name: String,
    /// Size in bytes.
    pub size: u64,
    /// Modified, unix milliseconds.
    pub modified_ms: i64,
}

/// Whether a request can be approved here: it is checked against this app's unlocked vault.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub(crate) enum Binding {
    /// Bound to the unlocked vault: it may be approved.
    #[default]
    Bound,
    /// No unlocked vault, so nothing can check it: unlock first.
    Locked,
    /// A vault is unlocked and the request is bound to another one.
    Foreign,
}

impl Binding {
    /// The request may be approved here.
    pub(crate) fn approvable(self) -> bool {
        self == Self::Bound
    }
}

/// One MCP request waiting for a person. Built from structured fields only.
#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub(crate) struct PendingRow {
    /// Id for approve and deny.
    pub id: String,
    /// `token`, `password` or `passkey`.
    pub op: String,
    /// The vault item name.
    pub name: String,
    /// Relying party of a passkey request: the request's own `rp_id` field, a host name.
    pub rp_id: Option<String>,
    /// Account name of a passkey request.
    pub user_name: Option<String>,
    /// The process that asked, when the record says.
    pub process: Option<String>,
    /// Whether this app's unlocked vault is the one the request is bound to.
    pub binding: Binding,
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn errors_become_fixed_sentences_without_the_inner_text() {
        let bad = message(&Error::Bad(
            "invalid type: string \"sk-secret-123\"".to_owned(),
        ));
        assert_eq!(bad.kind, FailKind::Damaged);
        assert!(!bad.text.contains("sk-secret"));
        let io = message(&Error::Io(std::io::Error::other("C:\\secret\\path")));
        assert!(!io.text.contains("secret"));
        assert_eq!(message(&Error::Passphrase).text, "Passphrase refused");
        assert_eq!(message(&Error::Newer).kind, FailKind::Newer);
        assert!(Fail::from(HelloError::NotFound).text.contains("reset"));
    }
}
