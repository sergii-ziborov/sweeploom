//! Fixture alerts of agent sessions and known-app polls (F1), for the shot
//! tour and UI tests. Debug builds only. Addresses are TEST-NET, paths are
//! under `C:\Users\demo`.

use std::path::PathBuf;
use std::time::{Duration, SystemTime};

use sweeploom_core::ProcessKey;

use super::demo::{Spec, alert, base};
use super::origin::{Link, Origin, Trust};
use super::types::{Alert, AlertId, Severity};

const CLAUDE: &str =
    r"C:\Users\demo\AppData\Local\Claude-Data\claude_1\claude-code\2.1.341\claude.exe";
const CODEX: &str = r"C:\Users\demo\AppData\Roaming\npm\node_modules\@openai\codex\codex.exe";
const CMD: &str = r"C:\Windows\System32\cmd.exe";
const PS: &str = r"C:\Windows\System32\WindowsPowerShell\v1.0\powershell.exe";
const PWSH: &str = r"C:\Program Files\PowerShell\7\pwsh.exe";
const PROJECT: &str = r"C:\Users\demo\Documents\GitHub\MyProjects";
const SCRATCH: &str =
    r"C:\Users\demo\AppData\Local\Temp\claude\s\8131\scratchpad\bj\tgt-stk\prod\stkh.exe";

/// Claude Code's PowerShell tool wrapper: long, one line, no spaces to break at.
const WRAPPER: &str = "powershell.exe -NoProfile -NonInteractive -ExecutionPolicy Bypass -Command \
    \"$claudeCwd='C:\\Users\\demo\\Documents\\GitHub\\MyProjects';Set-Location -LiteralPath \
    $claudeCwd;$claudeOut=& {cargo +stable test --workspace --all-features 2>&1};$claudeCode=\
    $LASTEXITCODE;$claudeOut|Out-String -Width 4096;node \
    C:\\Users\\demo\\.claude\\hooks\\mcp.mjs --event post-tool --tool PowerShell --code \
    $claudeCode;exit $claudeCode\"";

const SCRIPT: &str = "$claudeCwd = 'C:\\Users\\demo\\Documents\\GitHub\\MyProjects'\n\
    Set-Location -LiteralPath $claudeCwd\n\
    Get-ChildItem -Recurse -Filter *.rs | Measure-Object -Line\n\
    node \"$env:USERPROFILE\\.claude\\hooks\\mcp.mjs\" --event post-tool";

/// What `powershell -EncodedCommand` takes: base64 of UTF-16LE.
fn encode(script: &str) -> String {
    const ABC: &[u8] = b"ABCDEFGHIJKLMNOPQRSTUVWXYZabcdefghijklmnopqrstuvwxyz0123456789+/";
    let bytes: Vec<u8> = script.encode_utf16().flat_map(u16::to_le_bytes).collect();
    let mut out = String::new();
    for chunk in bytes.chunks(3) {
        let n =
            chunk.iter().fold(0u32, |acc, b| (acc << 8) | u32::from(*b)) << (8 * (3 - chunk.len()));
        for i in 0..4 {
            let pad = i > chunk.len();
            out.push(if pad {
                '='
            } else {
                ABC[((n >> (18 - 6 * i)) & 63) as usize] as char
            });
        }
    }
    out
}

fn link(name: &str, pid: u32, exe: &str, trust: Trust, alive: bool) -> Link {
    let signed = trust == Trust::Signed;
    let tool = (name == "claude.exe").then(|| "Claude Code".to_owned());
    Link {
        name: name.to_owned(),
        pid,
        exe: Some(PathBuf::from(exe)),
        alive,
        trust,
        publisher: signed.then(|| "Demo Publisher".to_owned()),
        tool,
    }
}

fn origin(tool: &str, anchor: ProcessKey, cwd: &str, chain: Vec<Link>, built: bool) -> Origin {
    let trusted = chain
        .iter()
        .all(|l| l.trust.holds() || l.trust == Trust::Built);
    Origin {
        tool: tool.to_owned(),
        pid: anchor.pid,
        started_ms: anchor.started_at_unix_ms,
        cwd: Some(PathBuf::from(cwd)),
        chain,
        trusted,
        built,
    }
}

/// Give the alert its agent origin, its own key and an Info level when trusted.
fn attributed(mut alert: Alert, origin: Origin) -> Alert {
    let exe = alert
        .actor
        .exe
        .as_deref()
        .map_or(String::new(), |p| p.display().to_string());
    // Only a trusted session's own activity gets an alert of its own (Info).
    if origin.trusted {
        let key = format!(
            "{}|agent:{}",
            exe.to_lowercase(),
            origin.tool.to_lowercase()
        );
        alert.id = AlertId::new(alert.rule.id, &key, &alert.target);
        alert.severity = Severity::Info;
    }
    alert.origin = Some(origin);
    alert
}

fn cmdline(title: &str, target: &str, count: u32, mins: u64) -> Spec {
    let mut spec = base("app.cmdline", Severity::Medium, "powershell.exe", title);
    spec.exe = Some(PS);
    spec.target = target.to_owned();
    spec.count = count;
    spec.mins = mins;
    spec.identity = "verified: powershell";
    spec.parent = Some(("cmd.exe", CMD));
    spec.grand = Some("claude.exe");
    spec
}

fn claude_alerts(now: SystemTime, anchor: ProcessKey) -> Vec<Alert> {
    let claude = |alive| link("claude.exe", anchor.pid, CLAUDE, Trust::Signed, alive);
    let bypass_t = "powershell.exe ran a command line with policy bypass from cmd.exe";
    let mut bypass = alert(cmdline(bypass_t, "policy bypass", 169, 0), now, 30112);
    for card in [&mut bypass.card, &mut bypass.last_card]
        .into_iter()
        .flatten()
    {
        card.command = WRAPPER.to_owned();
    }
    let chain = vec![
        link("powershell.exe", 30112, PS, Trust::System, true),
        link("cmd.exe", 30108, CMD, Trust::System, false),
        claude(true),
    ];
    let bypass = attributed(bypass, origin("Claude Code", anchor, PROJECT, chain, false));
    let enc_t = "powershell.exe ran a command line with encoded command from claude.exe";
    let mut enc = alert(cmdline(enc_t, "encoded", 76, 1), now, 30240);
    let command = format!(
        "powershell.exe -NoProfile -NonInteractive -EncodedCommand {}",
        encode(SCRIPT)
    );
    let decoded =
        super::decode::powershell("powershell.exe", &command).map(|d| super::decode::shown(&d));
    for card in [&mut enc.card, &mut enc.last_card].into_iter().flatten() {
        card.command.clone_from(&command);
        card.decoded.clone_from(&decoded);
        card.parent = Some((
            "claude.exe".to_owned(),
            Some(PathBuf::from(CLAUDE)),
            String::new(),
        ));
        card.grandparent = None;
    }
    let chain = vec![
        link("powershell.exe", 30240, PS, Trust::System, true),
        claude(true),
    ];
    let enc = attributed(enc, origin("Claude Code", anchor, PROJECT, chain, false));
    let mut stkh = base(
        "app.temp_exe",
        Severity::Low,
        "stkh.exe",
        "stkh.exe runs from Temp",
    );
    stkh.exe = Some(SCRATCH);
    stkh.target = "stkh".to_owned();
    stkh.mins = 6;
    stkh.command = SCRATCH;
    stkh.parent = Some(("powershell.exe", PS));
    stkh.evidence = vec![(
        360,
        "Running for 2 min from the session's scratch folder".to_owned(),
    )];
    let chain = vec![
        link("stkh.exe", 30388, SCRATCH, Trust::Built, true),
        link("powershell.exe", 30380, PS, Trust::System, false),
        claude(true),
    ];
    let stkh = attributed(
        alert(stkh, now, 30388),
        origin("Claude Code", anchor, PROJECT, chain, true),
    );
    vec![bypass, enc, stkh]
}

fn other_alerts(now: SystemTime) -> Vec<Alert> {
    let started = now - Duration::from_secs(5400);
    let codex_key = ProcessKey::new(41020, Some(started));
    let codex_t = "pwsh.exe ran a command line with policy bypass from codex.exe";
    let mut codex = cmdline(codex_t, "policy bypass", 12, 4);
    codex.actor = "pwsh.exe".to_owned();
    codex.exe = Some(PWSH);
    codex.parent = Some(("codex.exe", CODEX));
    codex.grand = None;
    let chain = vec![
        link("pwsh.exe", 41377, PWSH, Trust::Signed, true),
        link("codex.exe", 41020, CODEX, Trust::Signed, true),
    ];
    let codex_cwd = r"C:\Users\demo\Documents\GitHub\analytics";
    let codex = attributed(
        alert(codex, now, 41377),
        origin("Codex", codex_key, codex_cwd, chain, false),
    );
    // A program named claude.exe in Temp: named, but not trusted.
    let fake_exe = r"C:\Users\demo\AppData\Local\Temp\claude.exe";
    let fake_key = ProcessKey::new(52210, Some(now - Duration::from_secs(900)));
    let fake_t = "powershell.exe ran a command line with policy bypass from cmd.exe";
    let chain = vec![
        link("powershell.exe", 52230, PS, Trust::System, true),
        link("cmd.exe", 52221, CMD, Trust::System, true),
        link("claude.exe", 52210, fake_exe, Trust::Unknown, true),
    ];
    let fake = alert(cmdline(fake_t, "policy bypass", 2, 3), now, 52230);
    let fake = attributed(
        fake,
        origin(
            "Claude Code",
            fake_key,
            r"C:\Users\demo\Downloads",
            chain,
            false,
        ),
    );
    let poll = |name: &str, exe: &'static str, dest: &str, every: u32, count: u32, pid: u32| {
        let title = format!("{name} checks {dest} about every {every} s (known app update/poll)");
        let mut spec = base("net.beacon", Severity::Low, name, &title);
        spec.exe = Some(exe);
        spec.target = dest.to_owned();
        spec.count = count;
        spec.identity = if name.starts_with("GitHub") {
            "verified: github-desktop"
        } else {
            "verified: onedrive"
        };
        spec.evidence = vec![(60, format!("Connected to {dest}:443 for 2 s, then closed"))];
        let mut alert = alert(spec, now, pid);
        alert.poll = true;
        alert.dest = Some(dest.to_owned());
        alert
    };
    let desktop = r"C:\Users\demo\AppData\Local\GitHubDesktop\app-3.4.9\GitHubDesktop.exe";
    let onedrive = r"C:\Users\demo\AppData\Local\Microsoft\OneDrive\OneDrive.exe";
    vec![
        codex,
        fake,
        poll("GitHubDesktop.exe", desktop, "192.0.2.135", 317, 21, 18840),
        poll("OneDrive.exe", onedrive, "198.51.100.40", 120, 44, 9112),
    ]
}

/// Agent activity of two sessions, a fake `claude.exe` that is not trusted,
/// and two signed apps' polls. `anchor` is the Claude Code session process
/// the chips open (a real session in the shot tour), else a made-up one.
pub(crate) fn alerts(anchor: Option<ProcessKey>) -> Vec<Alert> {
    let now = SystemTime::now();
    let started = now - Duration::from_secs(3 * 3600);
    let fallback = ProcessKey::new(21496, Some(started));
    let anchor = anchor
        .filter(|key| key.started_at_unix_ms > 0)
        .unwrap_or(fallback);
    let mut all = claude_alerts(now, anchor);
    all.extend(other_alerts(now));
    all
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn the_agent_fixture_has_groups_a_stranger_and_polls() {
        let all = alerts(None);
        let info = all.iter().filter(|a| a.severity == Severity::Info).count();
        assert_eq!(info, 4);
        let fake = all
            .iter()
            .find(|a| a.origin.as_ref().is_some_and(|o| !o.trusted));
        assert_eq!(fake.map(|a| a.severity), Some(Severity::Medium));
        assert_eq!(all.iter().filter(|a| a.poll).count(), 2);
        let decoded = all.iter().find_map(|a| a.card.as_ref()?.decoded.clone());
        assert!(decoded.is_some_and(|text| text.contains("mcp.mjs")));
        let mut ids: Vec<_> = all.iter().map(|a| a.id).collect();
        ids.sort();
        ids.dedup();
        assert_eq!(ids.len(), all.len());
    }
}
