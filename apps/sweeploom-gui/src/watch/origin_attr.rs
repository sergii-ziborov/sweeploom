//! Working out the origin of each finding from the lineage, and what it does
//! to the finding: a trusted agent session's own activity drops to Info and
//! gets its own alert, so it never folds into a stranger's alert.

use sweeploom_core::{ProcessSnapshot, SessionKind};

use super::super::allow::Identity;
use super::super::finding::Finding;
use super::super::lineage::Node;
use super::super::memory::Memory;
use super::super::places::{Places, under};
use super::super::sigs::Sig;
use super::super::types::Severity;
use super::{Link, Origin, Trust};

/// Rules about secrets keep their severity even inside an agent session: an
/// agent reading browser logins or wallets is what a prompt injection does.
const KEEP_SEVERITY: &[&str] = &[
    "file.browser_secrets",
    "file.ssh_keys",
    "file.cloud_creds",
    "file.password_db",
    "file.wallet",
];
/// Scratch folders agents build and run programs in, below Temp or home.
const TEMP_DIRS: &[&str] = &["claude", "codex"];
const HOME_DIRS: &[&str] = &[".claude", ".codex", ".cursor"];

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
        Sig::Valid(name) => Some((Trust::Signed, Some(name))),
        Sig::Unsupported => Some((Trust::PathOnly, None)),
        Sig::Invalid => Some((Trust::Unknown, None)),
        Sig::Pending => None,
    }
}

/// `exe` sits in an agent's scratch folder, a build output folder, or a
/// project folder a session works in (`cwds`, canonical).
pub(crate) fn agent_dir(exe: &str, places: &Places, cwds: &[&str]) -> bool {
    let sep = places.sep();
    let temp = (places.temp.iter())
        .any(|dir| (TEMP_DIRS.iter()).any(|sub| under(exe, &places.join(dir, sub), sep)));
    let home = (HOME_DIRS.iter()).any(|sub| under(exe, &places.join(&places.home, sub), sep));
    let target = exe.split(sep).any(|part| part.contains("target"));
    // A session in the home folder or a drive root does not make all of it a work folder.
    let deep = |dir: &&str| dir.split(sep).filter(|part| !part.is_empty()).count() >= 3;
    let cwd = (cwds.iter())
        .filter(|dir| **dir != places.home && deep(dir))
        .any(|dir| under(exe, dir, sep));
    temp || home || target || cwd
}

enum Judged {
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

fn judge(finding: &Finding, places: &Places, mem: &Memory, now_ms: u64) -> Judged {
    let Some(key) = finding.proc else {
        return Judged::Plain;
    };
    let chain = mem.lineage.chain(key);
    let Some((_, actor)) = chain.first() else {
        return Judged::Plain;
    };
    let anchor = (chain.iter().position(|(_, node)| node.top))
        .or_else(|| chain.iter().position(|(_, node)| node.tool.is_some()));
    let cwds: Vec<&str> = (chain.iter())
        .filter_map(|(_, n)| n.cwd_c.as_deref())
        .collect();
    let built = actor
        .exe_c
        .as_deref()
        .is_some_and(|exe| !actor.system && agent_dir(exe, places, &cwds));
    let Some(at) = anchor.or(built.then_some(chain.len() - 1)) else {
        return Judged::Plain;
    };
    let mut links = Vec::with_capacity(at + 1);
    for (index, (key, node)) in chain[..=at].iter().enumerate() {
        let Some((mut trust, publisher)) = trust(node, mem, now_ms) else {
            return Judged::Defer;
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

/// Attach origins; trusted agent activity becomes Info under its own actor
/// key. A finding whose chain is still waiting for a signature check is held
/// back: the next sample finds it again.
pub(crate) fn attribute(findings: &mut Vec<Finding>, places: &Places, mem: &Memory, now_ms: u64) {
    findings.retain_mut(|finding| match judge(finding, places, mem, now_ms) {
        Judged::Defer => false,
        Judged::Plain => true,
        Judged::Found(origin) => {
            let calm = origin.trusted
                && finding.severity < Severity::High
                && !KEEP_SEVERITY.contains(&finding.rule);
            if calm {
                finding.severity = Severity::Info;
                let tool = origin.tool.to_lowercase();
                finding.actor_key = format!("{}|agent:{tool}", finding.actor_key);
            }
            finding.origin = Some(origin);
            true
        }
    });
}
