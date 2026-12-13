//! Working out the origin of each finding from the lineage, and what it does
//! to the finding: a trusted agent session's own activity drops to Info and
//! gets its own alert, so it never folds into a stranger's alert.

use sweeploom_core::{ProcessSnapshot, SessionKind};

use super::super::allow::Identity;
use super::super::engine::SECRET_RULES;
use super::super::finding::Finding;
use super::super::lineage::Node;
use super::super::memory::Memory;
use super::super::places::{Places, under};
use super::super::sigs::Sig;
use super::super::types::Severity;
use super::signer;
use super::{Link, Origin, Trust};

/// Scratch folders agents build and run programs in, below Temp or home.
const TEMP_DIRS: &[&str] = &["claude", "codex"];
const HOME_DIRS: &[&str] = &[".claude", ".codex", ".cursor"];
/// Tools that serve a project rather than are an agent session. A verified
/// chain up to one of them is named in the alert but never calms it.
pub(super) const HELPERS: &[&str] = &[
    "MCP server",
    "Dev server",
    "Build",
    "Test runner",
    "Language server",
];
/// How long a finding waits for a signature answer before it is judged as is.
const HOLD_MS: u64 = 150_000;
/// Findings waiting at most; more are judged at once.
const HOLD_MAX: usize = 256;

/// The agent or tool kind of a process, and whether it is a whole session
/// (Claude Code, Codex, VS Code) rather than a helper (MCP server, dev server).
pub(crate) fn tool_of(process: &ProcessSnapshot, ident: Identity) -> Option<(&'static str, bool)> {
    let kind = sweeploom_session::classify_process(process).map(|found| found.kind);
    let desktop = || {
        process.exe.as_deref().is_some_and(|exe| {
            let lower = exe.to_string_lossy().to_lowercase();
            lower.contains("windowsapps") || lower.contains("claude.app")
        })
    };
    let found = match kind {
        Some(SessionKind::ClaudeCode) if desktop() => ("Claude app", true),
        Some(SessionKind::ClaudeCode) => ("Claude Code", true),
        Some(SessionKind::Codex) => ("Codex", true),
        Some(SessionKind::Cursor) => ("Cursor", true),
        Some(SessionKind::OpenCode) => ("OpenCode", true),
        Some(SessionKind::Gemini) => ("Gemini CLI", true),
        Some(SessionKind::Grok) => ("Grok", true),
        Some(SessionKind::Mcp) => ("MCP server", false),
        Some(SessionKind::DevServer) => ("Dev server", false),
        Some(SessionKind::Build) => ("Build", false),
        Some(SessionKind::TestRunner) => ("Test runner", false),
        Some(SessionKind::LanguageServer) => ("Language server", false),
        _ if ident.is_id("vscode") => ("VS Code", true),
        _ if ident.is_id("ai-editors") => ("AI editor", true),
        _ => return None,
    };
    Some(found)
}

/// What one lineage node proved, or `None` while its signature is being checked.
fn trust(node: &Node, mem: &Memory, now_ms: u64) -> Option<(Trust, Option<String>)> {
    if node.system {
        return Some((Trust::System, None));
    }
    let (Identity::Verified(_), Some(exe)) = (node.ident, &node.exe_c) else {
        return Some((Trust::Unknown, None));
    };
    match mem.sigs.get(exe, now_ms) {
        Sig::Valid(name) if signer::fits(node, &name) => Some((Trust::Signed, Some(name))),
        Sig::Valid(name) => Some((Trust::Foreign, Some(name))),
        Sig::Unsupported => Some((Trust::PathOnly, None)),
        Sig::Invalid => Some((Trust::Unknown, None)),
        Sig::Pending => None,
    }
}

/// `exe` is inside a cargo output folder: `target/debug/..`, `target/release/..`
/// or `target/<triple>/debug|release/..`, never just a name with "target" in it.
fn cargo_output(parts: &[&str]) -> bool {
    let profile = |part: Option<&&str>| matches!(part, Some(&"debug" | &"release"));
    parts.iter().enumerate().any(|(at, part)| {
        *part == "target"
            && ((profile(parts.get(at + 1)) && parts.len() > at + 2)
                || (parts.get(at + 1).is_some_and(|triple| triple.contains('-'))
                    && profile(parts.get(at + 2))
                    && parts.len() > at + 3))
    })
}

/// `exe` sits in an agent's scratch folder, a build output folder, or a
/// project folder a session works in (`cwds`, canonical).
pub(crate) fn agent_dir(exe: &str, places: &Places, cwds: &[&str]) -> bool {
    let sep = places.sep();
    let temp = (places.temp.iter())
        .any(|dir| (TEMP_DIRS.iter()).any(|sub| under(exe, &places.join(dir, sub), sep)));
    let home = (HOME_DIRS.iter()).any(|sub| under(exe, &places.join(&places.home, sub), sep));
    let parts: Vec<&str> = exe.split(sep).collect();
    // A session in the home folder or a drive root does not make all of it a work folder.
    let deep = |dir: &&str| dir.split(sep).filter(|part| !part.is_empty()).count() >= 3;
    let cwd = (cwds.iter())
        .filter(|dir| **dir != places.home && deep(dir))
        .any(|dir| under(exe, dir, sep));
    temp || home || cargo_output(&parts) || cwd
}

enum Judged {
    /// A signature answer is missing and the finding may wait for it.
    Defer,
    Plain,
    Found(Origin),
}

fn link(
    key: sweeploom_core::ProcessKey,
    node: &Node,
    trust: Trust,
    publisher: Option<String>,
) -> Link {
    Link {
        name: node.name.clone(),
        pid: key.pid,
        exe: node.exe.clone(),
        alive: node.alive,
        trust,
        publisher,
        tool: node.tool.map(str::to_owned),
    }
}

/// Alerts attribution may lower: not High, and not about secrets (an agent
/// reading browser logins, keys or wallets is what a prompt injection does).
fn lowerable(finding: &Finding) -> bool {
    finding.severity < Severity::High && !SECRET_RULES.contains(&finding.rule)
}

/// The origin of `finding`. With `wait`, a link whose signature is still being
/// checked defers the finding; without it that link counts as `Checking`.
fn judge(finding: &Finding, places: &Places, mem: &Memory, now_ms: u64, wait: bool) -> Judged {
    let Some(key) = finding.proc else {
        return Judged::Plain;
    };
    let chain = mem.lineage.chain(key);
    let Some((_, actor)) = chain.first() else {
        return Judged::Plain;
    };
    // A session first; a helper tool only names the origin.
    let anchor = (chain.iter().position(|(_, node)| node.top))
        .or_else(|| chain.iter().position(|(_, node)| node.tool.is_some()));
    // Work folders come from the session above the actor, never from the
    // actor's own folder: every program runs inside its own folder.
    let cwds: Vec<&str> = (anchor.filter(|at| *at > 0))
        .and_then(|at| chain[at].1.cwd_c.as_deref())
        .into_iter()
        .collect();
    let built = anchor != Some(0)
        && (actor.exe_c.as_deref())
            .is_some_and(|exe| !actor.system && agent_dir(exe, places, &cwds));
    let Some(at) = anchor.or(built.then_some(chain.len() - 1)) else {
        return Judged::Plain;
    };
    let mut links = Vec::with_capacity(at + 1);
    for (index, (key, node)) in chain[..=at].iter().enumerate() {
        let (mut trust, publisher) = match trust(node, mem, now_ms) {
            Some(found) => found,
            None if wait => return Judged::Defer,
            None => (Trust::Checking, None),
        };
        if index == 0 && trust == Trust::Unknown && built {
            trust = Trust::Built;
        }
        links.push(link(*key, node, trust, publisher));
    }
    let (anchor_key, anchor_node) = chain[at];
    let found = anchor.is_some();
    let ends_well = links
        .last()
        .is_some_and(|l| matches!(l.trust, Trust::Signed | Trust::PathOnly));
    let middle = links.len() < 2 || links[1..].iter().all(|l| l.trust.holds());
    let first = links
        .first()
        .is_some_and(|l| l.trust.holds() || l.trust == Trust::Built);
    Judged::Found(Origin {
        tool: anchor_node
            .tool
            .filter(|_| found)
            .unwrap_or_default()
            .to_owned(),
        pid: anchor_key.pid,
        started_ms: anchor_key.started_at_unix_ms,
        cwd: anchor_node.cwd.clone(),
        trusted: found && ends_well && middle && first,
        built,
        chain: links,
    })
}

/// Findings whose chain waits for a signature check. The next sample may not
/// find them again (a short-lived child is gone, a file rotation is minutes
/// away), so they are kept and judged again until the answer comes.
#[derive(Default)]
pub(crate) struct Held {
    list: Vec<(Finding, u64)>,
}

impl Held {
    /// Findings waiting (tests).
    #[cfg(test)]
    pub(crate) fn len(&self) -> usize {
        self.list.len()
    }

    fn has(&self, finding: &Finding) -> bool {
        self.list.iter().any(|(kept, _)| {
            kept.rule == finding.rule
                && kept.actor_key == finding.actor_key
                && kept.target == finding.target
                && kept.key == finding.key
        })
    }
}

/// Attach origins; a trusted agent session's own activity becomes Info under
/// its own actor key. Only findings attribution may lower wait for a pending
/// signature (for [`HOLD_MS`] at most); the others keep their severity at once.
pub(crate) fn attribute(
    findings: &mut Vec<Finding>,
    held: &mut Held,
    places: &Places,
    mem: &Memory,
    now_ms: u64,
) {
    let mut all = std::mem::take(&mut held.list);
    all.extend(findings.drain(..).map(|finding| (finding, now_ms)));
    for (mut finding, since) in all {
        let lower = lowerable(&finding);
        let wait = lower && now_ms.saturating_sub(since) <= HOLD_MS && held.list.len() < HOLD_MAX;
        match judge(&finding, places, mem, now_ms, wait) {
            Judged::Defer => {
                if !held.has(&finding) {
                    held.list.push((finding, since));
                }
            }
            Judged::Plain => findings.push(finding),
            Judged::Found(origin) => {
                if origin.trusted && !origin.helper() && lower {
                    finding.severity = Severity::Info;
                    let tool = origin.tool.to_lowercase();
                    finding.actor_key = format!("{}|agent:{tool}", finding.actor_key);
                }
                finding.origin = Some(origin);
                findings.push(finding);
            }
        }
    }
}
