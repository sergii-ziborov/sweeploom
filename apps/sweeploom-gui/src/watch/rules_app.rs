//! App rules over the process list (W.3). Cost: O(processes).

use super::allow::{Identity, entries_named, group};
use super::finding::Finding;
use super::procs::Proc;
use super::rules::Ctx;
use super::rules_net::RUNDLL_BENIGN;
use super::types::Severity;

const OFFICE: &[&str] = &[
    "winword",
    "excel",
    "powerpnt",
    "outlook",
    "olk",
    "onenote",
    "msaccess",
    "mspub",
    "visio",
    "acrord32",
    "acrobat",
    "microsoft word",
    "microsoft excel",
    "microsoft powerpoint",
    "microsoft outlook",
];
const BROWSERS: &[&str] = &[
    "chrome", "msedge", "firefox", "brave", "vivaldi", "opera", "chromium",
];
const SCRIPT_HOSTS: &[&str] = &["wscript", "cscript", "mshta"];
const SHELLS: &[&str] = &[
    "cmd",
    "powershell",
    "pwsh",
    "wscript",
    "cscript",
    "mshta",
    "rundll32",
    "regsvr32",
    "certutil",
    "bitsadmin",
];
const MAC_SHELLS: &[&str] = &[
    "sh",
    "bash",
    "zsh",
    "osascript",
    "curl",
    "python",
    "python3",
];
const NATIVE_MESSAGING: &[&str] = &["chrome-extension://", "moz-extension://", "--parent-window"];
const REMOTE_TOOLS: &[&str] = &[
    "anydesk",
    "screenconnect.clientservice",
    "screenconnect.windowsclient",
    "teamviewer",
    "teamviewer_service",
    "rustdesk",
    "ateraagent",
    "srservice",
    "strwinclt",
    "client32",
    "quickassist",
    "aa_v3",
    "ammyy",
    "ultraviewer_desktop",
    "ultraviewer_service",
    "logmein",
    "lmiguardiansvc",
    "gotoresolve",
    "simplehelp",
    "rutserv",
    "meshagent",
];

/// `app.masquerade`: a well-known name from the wrong folder, or a near miss.
pub(crate) fn masquerade(ctx: &Ctx, out: &mut Vec<Finding>) {
    for proc in &ctx.procs.list {
        let Some(exe) = &proc.exe_c else {
            continue;
        };
        if proc.dev_path || venv_python(proc, ctx) {
            continue;
        }
        // OS names count anywhere outside the OS folders. Other distinctive
        // names count outside install folders, where apps bundle their own copies.
        let os = |id: &str| matches!(id, "windows" | "defender" | "macos");
        let installed = ctx.places.install_root(exe);
        let exact = !matches!(proc.ident, Identity::Verified(_))
            && entries_named(&proc.norm)
                .iter()
                .any(|entry| entry.is(group::MASQ) && (os(entry.id) || !installed));
        let (severity, title) = if exact {
            (
                Severity::High,
                format!("{} runs from an unusual folder", proc.name),
            )
        } else if let Some(like) = near_miss(&proc.norm).filter(|_| !proc.system) {
            (
                Severity::Medium,
                format!("{} has a name close to {like}", proc.name),
            )
        } else {
            continue;
        };
        let text = format!("Running from {exe}");
        let finding = Finding::of(
            "app.masquerade",
            severity,
            proc,
            ctx.procs,
            proc.norm.clone(),
            title,
        );
        out.push(finding.evidence(exe.clone(), text));
    }
}

/// A virtual environment's interpreter (`<env>\Scripts\python.exe`,
/// `<env>/bin/python3`): Poetry, Hatch, pre-commit and virtualenvwrapper keep
/// them outside the project, and they are copies of a real install by design.
fn venv_python(proc: &Proc, ctx: &Ctx) -> bool {
    let sep = ctx.places.sep();
    let python = matches!(proc.norm.as_str(), "python" | "pythonw" | "python3");
    python
        && proc.exe_c.as_deref().is_some_and(|exe| {
            let dir = super::places::parent(exe, sep);
            matches!(super::places::file_name(dir, sep), "scripts" | "bin")
        })
}

fn parent_kind(parent: &Proc) -> Option<&'static str> {
    let name = parent.norm.as_str();
    if OFFICE.contains(&name) {
        Some("document app")
    } else if BROWSERS.contains(&name) {
        Some("browser")
    } else if SCRIPT_HOSTS.contains(&name) {
        Some("script host")
    } else {
        None
    }
}

/// `app.child_shell`: a document app, browser or script host started a shell.
pub(crate) fn child_shell(ctx: &Ctx, out: &mut Vec<Finding>) {
    for child in &ctx.procs.list {
        let Some(parent) = ctx.procs.parent(child) else {
            continue;
        };
        let Some(kind) = parent_kind(parent) else {
            continue;
        };
        let shells = if ctx.places.windows {
            SHELLS
        } else {
            MAC_SHELLS
        };
        if !shells.contains(&child.norm.as_str()) {
            continue;
        }
        let benign_rundll =
            child.norm == "rundll32" && RUNDLL_BENIGN.iter().any(|form| child.cmd_l.contains(form));
        let native = kind == "browser" && NATIVE_MESSAGING.iter().any(|m| child.cmd_l.contains(m));
        if benign_rundll || native {
            continue;
        }
        let title = format!("{} started {}", parent.name, child.name);
        let text = format!(
            "{} ({kind}, pid {}) started {} (pid {})",
            parent.name, parent.key.pid, child.name, child.key.pid
        );
        let finding = Finding::of(
            "app.child_shell",
            Severity::High,
            child,
            ctx.procs,
            parent.norm.clone(),
            title,
        );
        out.push(finding.evidence(child.instance(), text));
    }
}

/// Typed by the user: the parent is a terminal or IDE, or a shell inside one.
fn typed(parent: Option<&Proc>, ctx: &Ctx) -> bool {
    let ide = |proc: &Proc| proc.is(group::IDE_SHELL);
    let shell = |proc: &Proc| {
        matches!(
            proc.norm.as_str(),
            "cmd" | "powershell" | "pwsh" | "bash" | "sh" | "zsh"
        )
    };
    parent.is_some_and(|parent| {
        ide(parent) || (shell(parent) && ctx.procs.parent(parent).is_some_and(ide))
    })
}

/// `app.cmdline`: download-and-run, encoded or hidden command lines.
/// A download-and-run typed in a terminal (installers such as uv) is Medium;
/// a hidden or encoded one under the dev set or an IDE is Low.
pub(crate) fn cmdline(ctx: &Ctx, out: &mut Vec<Finding>) {
    for proc in &ctx.procs.list {
        let Some(hit) = super::cmdline::scan(&proc.norm, &proc.cmd_l) else {
            continue;
        };
        let parent = ctx.procs.parent(proc);
        let lure = parent.is_some_and(|parent| {
            parent_kind(parent).is_some() || (parent.norm == "explorer" && parent.system)
        });
        let typed = typed(parent, ctx);
        let dev = parent.is_some_and(|parent| parent.dev || parent.is(group::IDE_SHELL));
        let severity = match (lure, hit.high) {
            (true, _) => Severity::High,
            (false, true) if typed => Severity::Medium,
            (false, true) => Severity::High,
            (false, false) if typed || dev => Severity::Low,
            (false, false) => Severity::Medium,
        };
        let from = parent.map_or_else(String::new, |parent| format!(" from {}", parent.name));
        let title = format!("{} ran a command line with {}{from}", proc.name, hit.label);
        let text = format!("Command line: {}", super::redact::command(&proc.command));
        let finding = Finding::of("app.cmdline", severity, proc, ctx.procs, hit.label, title);
        out.push(finding.evidence(proc.instance(), text));
    }
}
/// `app.temp_exe`: a program from Temp or Downloads running for a minute.
/// Medium with a second signal on the same actor. Runs after the other rules.
pub(crate) fn temp_exe(ctx: &Ctx, out: &mut Vec<Finding>) {
    const SECOND: &[&str] = &[
        "net.odd_port",
        "net.raw_ip",
        "app.masquerade",
        "app.cmdline",
    ];
    let second = |key: &str, found: &[Finding]| {
        let signal = |rule: &str| SECOND.contains(&rule) || rule.starts_with("file.");
        found.iter().any(|f| f.actor_key == key && signal(f.rule))
            || ctx.book.has_open(key, &|rule| signal(rule))
    };
    let mut add = Vec::new();
    for proc in &ctx.procs.list {
        let Some(exe) = &proc.exe_c else {
            continue;
        };
        if !proc.odd || ctx.places.installer_like(exe) || proc.runtime.as_secs() < 60 {
            continue;
        }
        let severity = if second(&proc.actor_key, out) {
            Severity::Medium
        } else {
            Severity::Low
        };
        let title = format!("{} runs from {}", proc.name, place_label(ctx, exe));
        let text = format!("Running for {} s from {exe}", proc.runtime.as_secs());
        let finding = Finding::of(
            "app.temp_exe",
            severity,
            proc,
            ctx.procs,
            String::new(),
            title,
        );
        add.push(finding.evidence(proc.instance(), text));
    }
    out.extend(add);
}

fn place_label(ctx: &Ctx, exe: &str) -> &'static str {
    let at = |dir: &String| super::places::under(exe, dir, ctx.places.sep());
    if ctx.places.downloads.iter().any(at) {
        "Downloads"
    } else if ctx.places.temp.iter().any(at) {
        "Temp"
    } else {
        "a cache folder"
    }
}

#[path = "rules_app2.rs"]
mod more;
#[path = "rules_app_near.rs"]
mod near;

use near::near_miss;

pub(crate) use more::{browser_debug, exe_gone, hidden_hog, remote_access};

/// Names of remote-access tools.
pub(crate) fn remote_tool(norm: &str) -> bool {
    REMOTE_TOOLS.contains(&norm)
}

/// A browser process name.
pub(crate) fn browser_name(norm: &str) -> bool {
    BROWSERS.contains(&norm)
}
