//! Who started a process: the actor chain up to the agent session or tool
//! that owns it (Claude Code, Codex, Cursor, VS Code, an MCP server, a dev
//! server). Trust is anchored to each link's exe path plus its signature, never
//! to a name: a `claude.exe` in Temp is just a program called claude.

use std::path::{Path, PathBuf};

use serde::{Deserialize, Serialize};
use sweeploom_core::ProcessKey;

/// What one link of the chain proved about itself.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub(crate) enum Trust {
    /// An OS program in a folder only administrators can write.
    System,
    /// A known app in its usual folder, with a valid signature.
    Signed,
    /// A known app in its usual folder; this platform does not check signatures.
    PathOnly,
    /// Built by the agent session: under its scratch or work folder.
    Built,
    /// Nothing above: an unknown, unsigned or misplaced program.
    Unknown,
    /// Validly signed, but not by the publisher its name stands for.
    Foreign,
    /// Its signature is still being checked.
    Checking,
}

impl Trust {
    /// Trusted as a link between the actor and the session.
    pub(crate) fn holds(self) -> bool {
        matches!(self, Self::System | Self::Signed | Self::PathOnly)
    }

    /// Not trusted, and worth a warning tone in the chain list.
    pub(crate) fn warns(self) -> bool {
        matches!(self, Self::Unknown | Self::Foreign)
    }

    /// Short words for the chain list.
    pub(crate) fn label(self) -> &'static str {
        match self {
            Self::System => "Windows program",
            Self::Signed => "signed, usual folder",
            Self::PathOnly => "usual folder (signatures not checked on this system)",
            Self::Built => "built in the session's work folder",
            Self::Unknown => "not verified",
            Self::Foreign => "signed, but not by the publisher of this program",
            Self::Checking => "signature still being checked",
        }
    }
}

/// One process of the chain, as it was when the alert was made.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub(crate) struct Link {
    /// Image name.
    pub name: String,
    /// OS pid.
    pub pid: u32,
    /// Executable path.
    pub exe: Option<PathBuf>,
    /// Still running when the alert was made.
    pub alive: bool,
    /// What it proved.
    pub trust: Trust,
    /// Signer, when the signature was checked and valid.
    #[serde(default)]
    pub publisher: Option<String>,
    /// Agent or tool kind: "Claude Code", "MCP server" and the like.
    #[serde(default)]
    pub tool: Option<String>,
}

/// The agent session or tool behind an alert.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub(crate) struct Origin {
    /// "Claude Code", "Codex", "VS Code", "MCP server" ...
    pub tool: String,
    /// The session's anchor process: pid.
    pub pid: u32,
    /// The anchor's start time, unix ms (with `pid`, safe against pid reuse).
    pub started_ms: u64,
    /// The anchor's working folder.
    pub cwd: Option<PathBuf>,
    /// The actor first, the anchor last.
    pub chain: Vec<Link>,
    /// Every link is trusted: the alert is the session's own activity.
    pub trusted: bool,
    /// The actor's program sits in the session's scratch or work folder.
    pub built: bool,
}

impl Origin {
    /// The anchor process.
    pub(crate) fn key(&self) -> ProcessKey {
        ProcessKey {
            pid: self.pid,
            started_at_unix_ms: self.started_ms,
        }
    }

    /// Groups one session's alerts: tool plus anchor instance.
    pub(crate) fn session_key(&self) -> String {
        format!("{}|{}@{}", self.tool, self.pid, self.started_ms)
    }

    /// "Started by Claude Code (PID 21496, ~/Documents/GitHub/MyProjects)".
    pub(crate) fn chip(&self, home: &Path) -> String {
        if self.tool.is_empty() {
            return "Built in an agent's work folder".to_owned();
        }
        let place = self
            .cwd
            .as_deref()
            .map(|cwd| format!(", {}", crate::format::tilde(cwd, home)))
            .unwrap_or_default();
        let lead = match (self.chain.len() > 1, self.trusted) {
            (true, true) => "Started by",
            (false, true) => "Part of",
            // A name proves nothing: say the claim was not confirmed.
            (true, false) => "Started by unverified",
            (false, false) => "Part of unverified",
        };
        format!("{lead} {} (PID {}{place})", self.tool, self.pid)
    }

    /// The anchor is a helper tool (dev server, build, MCP server ...), not a
    /// whole agent session.
    pub(crate) fn helper(&self) -> bool {
        attr::HELPERS.contains(&self.tool.as_str())
    }

    /// One plain sentence on what the attribution means for the alert.
    pub(crate) fn verdict(&self) -> &'static str {
        match (self.trusted, self.built) {
            (true, _) if self.helper() => {
                "The chain is verified, but it reaches a helper tool, not an agent session. \
                 A helper runs whatever its project asks, so the alert keeps its severity."
            }
            (true, true) => {
                "A program built in this session's work folder, started by the session. Every \
                 other link is a signed app in its usual folder or a Windows program."
            }
            (true, false) => {
                "Every link of the chain is a signed app in its usual folder or a Windows \
                 program, so this is the session's own activity."
            }
            (false, true) => {
                "The program sits in an agent's scratch or work folder, but the chain to a \
                 trusted session could not be confirmed."
            }
            (false, false) => {
                "A link of the chain is not verified (unsigned, unknown, signed by someone \
                 else, outside its usual folder, or still being checked), so the alert keeps \
                 its severity."
            }
        }
    }
}

#[path = "origin_attr.rs"]
mod attr;
#[path = "origin_signer.rs"]
mod signer;

#[cfg(test)]
use attr::agent_dir;
pub(crate) use attr::{Held, attribute, tool_of};

#[cfg(test)]
#[path = "origin_more_tests.rs"]
mod more_tests;
#[cfg(test)]
#[path = "origin_tests.rs"]
mod tests;
