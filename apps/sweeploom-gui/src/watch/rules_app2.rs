//! App rules that need memory or flags: CPU hogs, browser remote control,
//! remote-access tools and deleted executables (W.3).

use std::time::Duration;

use super::super::SampleKind;
use super::super::allow::{Identity, group};
use super::super::finding::Finding;
use super::super::procs::Proc;
use super::super::rules::Ctx;
use super::super::types::Severity;
use super::{browser_name, remote_tool};

/// How long a hog must stay busy.
const HOG_FOR: Duration = Duration::from_secs(600);
/// How long a remote-access tool counts as new.
const DAY_SECS: f32 = 86_400.0;

/// `app.hidden_hog`: a program from an odd folder or Roaming kept a core busy.
/// Not judged from background samples.
pub(crate) fn hidden_hog(ctx: &Ctx, out: &mut Vec<Finding>) {
    if ctx.info.kind == SampleKind::Background {
        return;
    }
    let skip = group::P2P_CALLS_GAMES | group::BROWSER;
    for proc in &ctx.procs.list {
        let Some(exe) = &proc.exe_c else {
            continue;
        };
        if proc.dev || proc.system || proc.is(skip) || !(proc.odd || ctx.places.in_roaming(exe)) {
            continue;
        }
        let Some(slot) = ctx.mem.cpu.get(&proc.key) else {
            continue;
        };
        let Some(since) = slot.above_since else {
            continue;
        };
        let busy = ctx.age(since);
        if busy < HOG_FOR.as_secs_f32() {
            continue;
        }
        let minutes = busy / 60.0;
        let title = format!(
            "{} kept a CPU core {:.0} % busy for {minutes:.0} minutes",
            proc.name, slot.value
        );
        let text = format!(
            "Average {:.0} % of one core for {minutes:.0} min, from {exe}",
            slot.value
        );
        let finding = Finding::of(
            "app.hidden_hog",
            Severity::Low,
            proc,
            ctx.procs,
            String::new(),
            title,
        );
        out.push(finding.evidence(proc.instance(), text));
    }
}

/// The value of `--flag=value` or `--flag value` in a lower-case command line.
fn flag_value<'a>(cmd: &'a str, flag: &str) -> Option<&'a str> {
    let at = cmd.find(flag)?;
    let rest = &cmd[at + flag.len()..];
    let rest = rest.strip_prefix('=').or_else(|| rest.strip_prefix(' '))?;
    let rest = rest.trim_start_matches('"');
    // Arguments arrive joined by spaces, so a value runs to the next ` --`.
    let value = rest.split(" --").next().unwrap_or(rest);
    Some(value.split('"').next().unwrap_or(value).trim())
}
/// No `--user-data-dir` (or the browser's own `User Data`) and no Firefox `-profile`.
fn default_profile(proc: &Proc) -> bool {
    // Firefox's `-profile <dir>`, as whole tokens. Chromium's
    // `--profile-directory=<name>` picks a profile inside the real User Data
    // folder, so it still counts as the default.
    let own = |token: &str| {
        matches!(token, "-profile" | "--profile")
            || token.starts_with("-profile=")
            || token.starts_with("--profile=")
    };
    if proc.cmd_l.split_whitespace().any(own) {
        return false;
    }
    match flag_value(&proc.cmd_l, "--user-data-dir") {
        None => true,
        Some(dir) => {
            let dir = dir.trim_end_matches(['\\', '/']);
            dir.ends_with("user data") && !dir.contains("temp")
        }
    }
}

/// `app.browser_debug`: a browser on the default profile opened for remote
/// control, or loading an extension from an odd folder.
pub(crate) fn browser_debug(ctx: &Ctx, out: &mut Vec<Finding>) {
    for proc in &ctx.procs.list {
        if !browser_name(&proc.norm) || proc.cmd_l.contains("--type=") {
            continue;
        }
        let default = default_profile(proc);
        let parent = ctx.procs.parent(proc);
        let trusted_parent = parent.is_some_and(|parent| {
            parent.is(group::BROWSER) || parent.dev || parent.is(group::IDE_SHELL)
        });
        let debug = proc.cmd_l.contains("--remote-debugging-port")
            || proc.cmd_l.contains("--remote-debugging-pipe");
        if debug && default {
            let severity = if trusted_parent {
                Severity::Medium
            } else {
                Severity::High
            };
            let from = parent.map_or_else(String::new, |parent| format!(" by {}", parent.name));
            let title = format!(
                "{} was opened for remote control with your profile{from}",
                proc.name
            );
            push(ctx, out, proc, severity, "remote debugging", title);
        }
        let Some(list) = flag_value(&proc.cmd_l, "--load-extension") else {
            continue;
        };
        let odd = list.split(',').any(|dir| {
            let dir = super::super::places::canon_str(dir, ctx.places.windows);
            ctx.places.odd_place(&dir)
        });
        if odd {
            let severity = if default {
                Severity::High
            } else {
                Severity::Medium
            };
            let title = format!("{} loaded an extension from {list}", proc.name);
            push(ctx, out, proc, severity, "load extension", title);
        }
    }
}

fn push(
    ctx: &Ctx,
    out: &mut Vec<Finding>,
    proc: &Proc,
    severity: Severity,
    target: &str,
    title: String,
) {
    let text = format!(
        "Command line: {}",
        super::super::redact::command(&proc.command)
    );
    let finding = Finding::of(
        "app.browser_debug",
        severity,
        proc,
        ctx.procs,
        target,
        title,
    );
    out.push(finding.evidence(proc.instance(), text));
}

/// `app.remote_access`: a remote-control tool is running. Low when it is the
/// verified install outside odd folders and not new; Medium otherwise, and for
/// the first day after Watch first saw the tool (the tech-support-scam case).
pub(crate) fn remote_access(ctx: &Ctx, out: &mut Vec<Finding>) {
    for proc in &ctx.procs.list {
        if !remote_tool(&proc.norm) {
            continue;
        }
        let verified = matches!(proc.ident, Identity::Verified(_));
        let first_sight = proc.exe_c.as_deref().is_some_and(|exe| {
            ctx.mem
                .exe_seen
                .peek(exe)
                .is_none_or(|first| ctx.age(super::super::memory::from_ms(*first)) < DAY_SECS)
        });
        let severity = if verified && !proc.odd && !first_sight {
            Severity::Low
        } else {
            Severity::Medium
        };
        let title = format!("{} is running", proc.name);
        let at = proc.exe_c.clone().unwrap_or_default();
        let text = format!("Running from {at}");
        let finding = Finding::of(
            "app.remote_access",
            severity,
            proc,
            ctx.procs,
            proc.norm.clone(),
            title,
        );
        out.push(finding.evidence(proc.instance(), text));
    }
}

/// `app.exe_gone`: the running program's file is gone and no newer version sits beside it.
pub(crate) fn exe_gone(ctx: &Ctx, out: &mut Vec<Finding>) {
    for proc in &ctx.procs.list {
        let Some(exe) = &proc.exe_c else {
            continue;
        };
        // Setup programs often delete their own unpacked copy while it runs.
        if proc.dev_path || proc.system || ctx.places.installer_like(exe) {
            continue;
        }
        let Some(meta) = ctx.mem.meta.peek(exe) else {
            continue;
        };
        if meta.exists != Some(false) || meta.sibling {
            continue;
        }
        let title = format!("{}'s file was deleted while it runs", proc.name);
        let text = format!("{exe} no longer exists");
        let finding = Finding::of(
            "app.exe_gone",
            Severity::Medium,
            proc,
            ctx.procs,
            String::new(),
            title,
        );
        out.push(finding.evidence(proc.instance(), text));
    }
}
