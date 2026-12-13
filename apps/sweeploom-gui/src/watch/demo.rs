//! Fixture alerts for the shot tour and for UI tests (spec W.10). Debug builds
//! only. Addresses are TEST-NET, paths are under `C:\Users\demo`.

use std::collections::VecDeque;
use std::path::PathBuf;
use std::time::{Duration, SystemTime};

use sweeploom_core::{ProcessKey, ProcessSafetyClass};

use super::catalog::by_id;
use super::types::{Actor, Alert, AlertId, AlertState, Evidence, ProcessCard, Severity};
use crate::netview::FlowHistory;

/// What a fixture alert needs beyond its rule.
pub(super) struct Spec {
    pub(super) rule: &'static str,
    pub(super) severity: Severity,
    pub(super) actor: String,
    pub(super) exe: Option<&'static str>,
    pub(super) target: String,
    pub(super) title: String,
    pub(super) count: u32,
    pub(super) mins: u64,
    pub(super) state: Option<AlertState>,
    pub(super) refired: bool,
    pub(super) command: &'static str,
    pub(super) parent: Option<(&'static str, &'static str)>,
    pub(super) grand: Option<&'static str>,
    pub(super) identity: &'static str,
    pub(super) evidence: Vec<(u64, String)>,
    pub(super) blind: Vec<&'static str>,
}

pub(super) fn alert(spec: Spec, now: SystemTime, pid: u32) -> Alert {
    let rule = by_id(spec.rule).expect("fixture rule exists");
    let ago = |mins: u64| now - Duration::from_secs(mins * 60);
    let card = ProcessCard {
        name: spec.actor.clone(),
        pid,
        exe: spec.exe.map(PathBuf::from),
        command: spec.command.to_owned(),
        parent: spec
            .parent
            .map(|(name, exe)| (name.to_owned(), Some(PathBuf::from(exe)), String::new())),
        grandparent: spec.grand.map(str::to_owned),
        started: Some(ago(spec.mins + 40)),
        class: ProcessSafetyClass::UserApp,
        identity: spec.identity,
        decoded: None,
    };
    let key = spec.exe.unwrap_or(&spec.actor).to_lowercase();
    Alert {
        id: AlertId::new(rule.id, &key, &spec.target),
        rule,
        severity: spec.severity,
        actor: Actor {
            name: spec.actor.clone(),
            exe: spec.exe.map(PathBuf::from),
        },
        target: spec.target,
        title: spec.title,
        first_seen: ago(spec.mins + 30),
        last_seen: ago(spec.mins),
        count: spec.count,
        evidence: spec
            .evidence
            .into_iter()
            .enumerate()
            .map(|(at, (secs, text))| Evidence {
                at: now - Duration::from_secs(secs),
                key: format!("{}-{at}", spec.rule),
                text,
            })
            .collect::<VecDeque<_>>(),
        card: Some(card.clone()),
        last_card: Some(card),
        blind: spec.blind,
        procs: Vec::new(),
        dest: None,
        service: None,
        path: None,
        state: spec.state.unwrap_or(AlertState::New),
        refired: spec.refired,
        origin: None,
        poll: false,
    }
}

pub(super) fn base(rule: &'static str, severity: Severity, actor: &str, title: &str) -> Spec {
    Spec {
        rule,
        severity,
        actor: actor.to_owned(),
        exe: None,
        target: String::new(),
        title: title.to_owned(),
        count: 1,
        mins: 2,
        state: None,
        refired: false,
        command: "",
        parent: None,
        grand: None,
        identity: "plain",
        evidence: Vec::new(),
        blind: Vec::new(),
    }
}

/// The public destination groups of `owner`'s flows (all flows when `None`),
/// in first-seen order: a marker must sit on its own app's connections.
pub(crate) fn public_dests(flows: &FlowHistory, owner: Option<ProcessKey>) -> Vec<String> {
    let mut seen: Vec<String> = Vec::new();
    let mine = flows
        .iter()
        .filter(|r| owner.is_none_or(|key| r.key.owner == key));
    for (record, remote) in mine.filter_map(|r| super::rules::public_remote(r).map(|a| (r, a))) {
        let group = super::rules_net::dest_of(record, remote);
        if !group.is_empty() && !seen.contains(&group) {
            seen.push(group);
        }
    }
    seen
}
fn high(now: SystemTime) -> Vec<Alert> {
    let temp = r"C:\Users\demo\AppData\Local\Temp\unknown.exe";
    let mut stealer = base(
        "file.browser_secrets",
        Severity::High,
        "unknown.exe",
        "unknown.exe had Chrome's saved-login database open",
    );
    stealer.exe = Some(temp);
    stealer.target = "BrowserStore".to_owned();
    stealer.count = 3;
    stealer.mins = 1;
    stealer.command = temp;
    stealer.parent = Some(("explorer.exe", r"C:\Windows\explorer.exe"));
    stealer.identity = "unverified";
    stealer.evidence = vec![
        (60, r"Had ~\AppData\Local\Google\Chrome\User Data\Default\Login Data open (checked every 60 s)".to_owned()),
        (180, r"Had ~\AppData\Local\Google\Chrome\User Data\Default\Cookies open".to_owned()),
        (300, r"Had ~\AppData\Local\Google\Chrome\User Data\Local State open".to_owned()),
    ];
    stealer.blind = vec!["File contents are never read; only that the file was open"];
    let mut shell = base(
        "app.child_shell",
        Severity::High,
        "powershell.exe",
        "WINWORD.EXE started PowerShell",
    );
    shell.exe = Some(r"C:\Windows\System32\WindowsPowerShell\v1.0\powershell.exe");
    shell.target = "winword.exe".to_owned();
    shell.mins = 9;
    shell.command = "powershell.exe -NoProfile -Command Get-Date";
    shell.parent = Some((
        "WINWORD.EXE",
        r"C:\Program Files\Microsoft Office\root\Office16\WINWORD.EXE",
    ));
    shell.grand = Some("explorer.exe");
    shell.identity = "verified: powershell";
    shell.evidence = vec![(
        540,
        "Started 2 s after WINWORD.EXE opened a document".to_owned(),
    )];
    let mut click = base(
        "app.cmdline",
        Severity::High,
        "powershell.exe",
        "PowerShell ran a hidden, encoded command",
    );
    click.exe = Some(r"C:\Windows\System32\WindowsPowerShell\v1.0\powershell.exe");
    click.target = "hidden-enc".to_owned();
    click.mins = 14;
    click.refired = true;
    click.command = "powershell.exe -w hidden -enc \u{2026} (412 chars)";
    click.parent = Some(("explorer.exe", r"C:\Windows\explorer.exe"));
    click.identity = "verified: powershell";
    click.evidence = vec![(
        840,
        "Command line has -w hidden and -enc, started from explorer.exe".to_owned(),
    )];
    click.blind = vec!["Which program made the change is not known"];
    [stealer, shell, click]
        .into_iter()
        .zip([4120, 5532, 6648])
        .map(|(spec, pid)| alert(spec, now, pid))
        .collect()
}

fn lower(now: SystemTime, owner: Option<&(ProcessKey, String)>, dests: &[String]) -> Vec<Alert> {
    let dest = |at: usize, fallback: &str| {
        dests
            .get(at)
            .cloned()
            .unwrap_or_else(|| fallback.to_owned())
    };
    let beacon_dest = dest(0, "203.0.113.7");
    let who = owner.map_or("updater.exe", |(_, name)| name.as_str());
    let mut beacon = base(
        "net.beacon",
        Severity::Medium,
        who,
        &format!("Repeated short connections to {beacon_dest} about every 60 s (14 seen)"),
    );
    beacon.exe = owner
        .is_none()
        .then_some(r"C:\Users\demo\AppData\Local\Temp\updater.exe");
    beacon.target = beacon_dest.clone();
    beacon.count = 14;
    beacon.mins = 0;
    beacon.identity = "unverified";
    beacon.evidence = vec![
        (
            60,
            format!("Connected to {beacon_dest}:8443 for 3 s, then closed (checked every 5 s)"),
        ),
        (
            120,
            format!("Connected to {beacon_dest}:8443 for 4 s, then closed"),
        ),
    ];
    let mut any = base(
        "app.remote_access",
        Severity::Medium,
        "AnyDesk.exe",
        "AnyDesk is running from Downloads",
    );
    any.exe = Some(r"C:\Users\demo\Downloads\AnyDesk.exe");
    any.target = "anydesk".to_owned();
    any.mins = 35;
    any.state = Some(AlertState::Seen);
    any.evidence = vec![(
        2100,
        "Running for 12 min from C:\\Users\\demo\\Downloads".to_owned(),
    )];
    let (raw_ip, raw_dest) = ("198.51.100.23", dest(1, "198.51.100.23"));
    let mut raw = base(
        "net.raw_ip",
        Severity::Low,
        "tasksync.exe",
        &format!("tasksync.exe talked to unnamed address {raw_ip} on port 22000"),
    );
    raw.exe = Some(r"C:\Users\demo\AppData\Roaming\TaskSync\tasksync.exe");
    raw.target = raw_ip.to_owned();
    raw.mins = 20;
    raw.evidence = vec![(1200, format!("Connection to {raw_ip}:22000"))];
    let mut tunnel = base(
        "net.tunnel",
        Severity::Low,
        "cloudflared.exe",
        "cloudflared is running a tunnel to the internet",
    );
    tunnel.exe = Some(r"C:\Program Files\cloudflared\cloudflared.exe");
    tunnel.target = "cloudflared".to_owned();
    tunnel.mins = 52;
    tunnel.identity = "verified: cloudflared";
    tunnel.command = "cloudflared.exe tunnel run demo";
    tunnel.evidence = vec![(3100, "Command line has `tunnel run`".to_owned())];
    let mut odd = base(
        "net.odd_port",
        Severity::Medium,
        "game.exe",
        "Connection to port 7777, often used by attack tools",
    );
    odd.exe = Some(r"C:\Users\demo\Games\game.exe");
    odd.target = "7777".to_owned();
    odd.mins = 180;
    odd.state = Some(AlertState::Dismissed {
        severity: Severity::Medium,
        at: now - Duration::from_secs(3600),
    });
    let mut out: Vec<Alert> = [beacon, any, raw, tunnel, odd]
        .into_iter()
        .zip([7210, 3004, 8120, 2200, 9901])
        .map(|(spec, pid)| alert(spec, now, pid))
        .collect();
    out[0].dest = Some(beacon_dest);
    out[0].service = Some("HTTPS-alt".to_owned());
    if let Some((key, _)) = owner {
        out[0].procs = vec![*key];
    }
    out[2].dest = Some(raw_dest);
    out
}

/// The eight alerts of the spec's shot table. The beacon is attributed to the
/// first fake net owner, on the first public destination, so the map and the
/// flows table can show their markers.
pub(crate) fn alerts(owners: &[(ProcessKey, String)], dests: &[String]) -> Vec<Alert> {
    let now = SystemTime::now();
    let mut all = high(now);
    all.extend(lower(now, owners.first(), dests));
    all
}

#[cfg(test)]
#[path = "demo_tests.rs"]
mod tests;
