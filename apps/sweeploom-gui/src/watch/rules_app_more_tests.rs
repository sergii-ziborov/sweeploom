//! More `app.*` rule tests: trusted install folders, agents and mutes.

use sweeploom_core::ProcessSnapshot;

use crate::watch::fixtures::{Bench, Build, proc};
use crate::watch::types::Severity;

const CMD: &str = r"C:\Windows\System32\cmd.exe";
const PS: &str = r"C:\Windows\System32\WindowsPowerShell\v1.0\powershell.exe";

fn once(processes: &[ProcessSnapshot]) -> Bench {
    let mut bench = Bench::new();
    bench.sample(0, processes);
    bench
}
#[test]
fn masquerade_stays_quiet_for_common_python_installs_and_fires_for_fake_os_folders() {
    for exe in [
        r"C:\ProgramData\anaconda3\python.exe",
        r"%L%\Google\Cloud SDK\google-cloud-sdk\platform\bundledpython\python.exe",
        r"~\ComfyUI\python_embeded\python.exe",
        r"~\.rye\py\cpython@3.12\python.exe",
        r"%L%\hatch\pythons\3.12\python\python.exe",
    ] {
        let python = proc(13, "python.exe", Some(exe));
        assert_eq!(once(&[python]).fired("app.masquerade"), None, "{exe}");
    }
    // A user-writable OS folder, or a folder merely named WindowsApps, is not the OS.
    for (name, exe) in [
        ("svchost.exe", r"C:\Windows\Tasks\svchost.exe"),
        ("chrome.exe", r"%L%\Temp\x\WindowsApps\chrome.exe"),
        ("outlook.exe", r"%L%\Microsoft\WindowsApps\outlook.exe"),
    ] {
        let fake = proc(14, name, Some(exe));
        assert_eq!(
            once(&[fake]).fired("app.masquerade"),
            Some(Severity::High),
            "{exe}"
        );
    }
}

#[test]
fn signed_per_user_installs_are_expected_places_and_unsigned_copies_still_alert() {
    // OneDrive and its helpers install per user, in any profile's Local folder;
    // the test checker calls every path valid unless it says "unsigned".
    for (name, exe) in [
        ("OneDrive.exe", r"%L%\Microsoft\OneDrive\OneDrive.exe"),
        (
            "FileCoAuth.exe",
            r"%L%\Microsoft\OneDrive\26.218.1108.0006\FileCoAuth.exe",
        ),
        (
            "OneDrive.exe",
            r"C:\Users\other\AppData\Local\Microsoft\OneDrive\OneDrive.exe",
        ),
        (
            "FileCoAuth.exe",
            r"D:\Users\demo\AppData\Local\Microsoft\OneDrive\26.1\FileCoAuth.exe",
        ),
        ("Teams.exe", r"%L%\Microsoft\Teams\current\Teams.exe"),
        ("slack.exe", r"%L%\Programs\slack\slack.exe"),
    ] {
        let app = proc(15, name, Some(exe));
        assert_eq!(once(&[app]).fired("app.masquerade"), None, "{exe}");
    }
    for exe in [
        r"%L%\Microsoft\OneDrive\unsigned\OneDrive.exe",
        r"C:\Users\other\AppData\Local\Microsoft\OneDrive\unsigned\FileCoAuth.exe",
    ] {
        let name = exe.rsplit('\\').next().unwrap_or(exe);
        let bench = once(&[proc(16, name, Some(exe))]);
        assert_eq!(bench.fired("app.masquerade"), Some(Severity::High), "{exe}");
    }
    // The same names elsewhere in the profile are still a masquerade.
    let temp = proc(17, "OneDrive.exe", Some(r"%L%\Temp\OneDrive.exe"));
    assert_eq!(once(&[temp]).fired("app.masquerade"), Some(Severity::High));
}

#[test]
fn claude_code_shell_commands_are_not_policy_bypass_alerts() {
    use sweeploom_core::ProcessSafetyClass::Agent;
    let bypass = "powershell.exe -NoProfile -NonInteractive -ExecutionPolicy Bypass -Command x";
    let claude = proc(
        10,
        "claude.exe",
        Some(r"%L%\Claude-Data\claude_1\claude-code\2.1.341\claude.exe"),
    )
    .class(Agent);
    let shell = proc(11, "cmd.exe", Some(CMD)).child_of(&claude);
    let ps = proc(12, "powershell.exe", Some(PS))
        .cmd(bypass)
        .child_of(&shell);
    let bench = once(&[claude, shell, ps]);
    assert_eq!(bench.fired("app.cmdline"), Some(Severity::Low));
    // The same command from a stranger stays Medium.
    let other = proc(10, "agent.exe", Some(r"%R%\x\agent.exe"));
    let shell = proc(11, "cmd.exe", Some(CMD)).child_of(&other);
    let ps = proc(12, "powershell.exe", Some(PS))
        .cmd(bypass)
        .child_of(&shell);
    assert_eq!(
        once(&[other, shell, ps]).fired("app.cmdline"),
        Some(Severity::Medium)
    );
}

#[test]
fn muting_one_command_pattern_leaves_the_other_patterns_of_the_app_alert() {
    let ps = proc(12, "powershell.exe", Some(PS))
        .cmd("powershell.exe -NoProfile -ExecutionPolicy Bypass -Command x");
    let mut bench = once(std::slice::from_ref(&ps));
    let alert = bench.alerts("app.cmdline")[0].clone();
    assert_eq!(alert.target, "policy bypass");
    bench.watch.mute(alert.id, false);
    let hidden =
        proc(13, "powershell.exe", Some(PS)).cmd("powershell.exe -w hidden -c start-process x.exe");
    bench.sample(10, &[ps, hidden]);
    let targets: Vec<&str> = bench
        .alerts("app.cmdline")
        .iter()
        .filter(|a| !a.state.is_dismissed())
        .map(|a| a.target.as_str())
        .collect();
    assert_eq!(targets, ["hidden window"]);
}
