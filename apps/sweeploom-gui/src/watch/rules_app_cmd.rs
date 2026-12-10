//! `app.cmdline` (W.3): download-and-run, encoded or hidden command lines, and
//! who started them.

use super::super::allow::group;
use super::super::procs::Proc;
use super::super::rules::Ctx;
use super::super::types::Severity;
use super::{Finding, parent_kind};
fn is_shell(proc: &Proc) -> bool {
    matches!(
        proc.norm.as_str(),
        "cmd" | "powershell" | "pwsh" | "bash" | "sh" | "zsh"
    )
}

/// What started the command: the parent, or, through up to three shells
/// (`claude.exe` > `cmd /c` > `powershell`), the first program that is not one.
fn host<'a>(parent: Option<&'a Proc>, ctx: &'a Ctx) -> Option<&'a Proc> {
    let mut at = parent;
    for _ in 0..3 {
        match at {
            Some(shell) if is_shell(shell) => at = ctx.procs.parent(shell),
            _ => break,
        }
    }
    at
}

/// Typed by the user: the host is a terminal or IDE.
fn typed(parent: Option<&Proc>, ctx: &Ctx) -> bool {
    host(parent, ctx).is_some_and(|host| host.is(group::IDE_SHELL))
}

/// `app.cmdline`: download-and-run, encoded or hidden command lines.
/// A download-and-run typed in a terminal (installers such as uv) is Medium;
/// a hidden or encoded one under the dev set or an IDE is Low.
pub(crate) fn cmdline(ctx: &Ctx, out: &mut Vec<Finding>) {
    for proc in &ctx.procs.list {
        let Some(hit) = super::super::cmdline::scan(&proc.norm, &proc.cmd_l) else {
            continue;
        };
        let parent = ctx.procs.parent(proc);
        let lure = parent.is_some_and(|parent| {
            parent_kind(parent).is_some() || (parent.norm == "explorer" && parent.system)
        });
        let typed = typed(parent, ctx);
        let dev = host(parent, ctx).is_some_and(|host| host.dev || host.is(group::IDE_SHELL));
        let severity = match (lure, hit.high) {
            (true, _) => Severity::High,
            (false, true) if typed => Severity::Medium,
            (false, true) => Severity::High,
            (false, false) if typed || dev => Severity::Low,
            (false, false) => Severity::Medium,
        };
        let from = parent.map_or_else(String::new, |parent| format!(" from {}", parent.name));
        let title = format!("{} ran a command line with {}{from}", proc.name, hit.label);
        let text = format!(
            "Command line: {}",
            super::super::redact::command(&proc.command)
        );
        let finding = Finding::of("app.cmdline", severity, proc, ctx.procs, hit.label, title);
        out.push(finding.evidence(proc.instance(), text));
    }
}
