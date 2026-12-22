//! The reason a generated folder is held back, or the caution to read before cleaning it.

use sweeploom_core::Candidate;

/// A muted reason beside a generated folder: `Blocked: ...` or `Warning: ...`.
#[derive(Clone, Debug, PartialEq, Eq)]
pub(crate) struct Chip {
    pub blocked: bool,
    pub text: String,
}

impl Chip {
    /// The first blocker, else the first caution. `None` for a plain, cleanable folder.
    pub(crate) fn of(candidate: &Candidate) -> Option<Self> {
        if let Some(text) = candidate.block_reason() {
            return Some(Self {
                blocked: true,
                text,
            });
        }
        candidate
            .warning_reasons()
            .into_iter()
            .next()
            .map(|text| Self {
                blocked: false,
                text,
            })
    }

    pub(crate) fn label(&self) -> String {
        let kind = if self.blocked { "Blocked" } else { "Warning" };
        format!("{kind}: {}", self.text)
    }
}
