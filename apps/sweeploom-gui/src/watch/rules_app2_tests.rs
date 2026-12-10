use sweeploom_core::ProcessSnapshot;

use crate::watch::SampleKind;
use crate::watch::fixtures::{Bench, Build, demo, proc};
use crate::watch::memory::ExeMeta;
use crate::watch::types::Severity;

fn once(processes: &[ProcessSnapshot]) -> Bench {
    let mut bench = Bench::new();
    bench.sample(0, processes);
    bench
}

fn hog(exe: &str, name: &str, minutes: u64, kind: SampleKind) -> Bench {
    let mut bench = Bench::new();
    bench.kind = kind;
    let step = if kind == SampleKind::Background {
        30
    } else {
        5
    };
    let busy = proc(10, name, Some(exe)).cpu(95.0);
    for secs in (0..=minutes * 60).step_by(step) {
        bench.sample(secs, std::slice::from_ref(&busy));
    }
    bench
}

#[test]
fn hidden_hog_fires_after_ten_busy_minutes_from_roaming() {
    let bench = hog(r"%R%\miner\svc.exe", "svc.exe", 11, SampleKind::Full);
    assert_eq!(bench.fired("app.hidden_hog"), Some(Severity::Low));
}

#[test]
fn hidden_hog_stays_quiet_for_short_installed_verified_and_background() {
    assert_eq!(
        hog(r"%R%\miner\svc.exe", "svc.exe", 9, SampleKind::Full).fired("app.hidden_hog"),
        None
    );
    assert_eq!(
        hog(r"%R%\Zoom\bin\Zoom.exe", "Zoom.exe", 11, SampleKind::Full).fired("app.hidden_hog"),
        None
    );
    let installed = hog(
        r"C:\Program Files\Encoder\enc.exe",
        "enc.exe",
        11,
        SampleKind::Full,
    );
    assert_eq!(installed.fired("app.hidden_hog"), None);
    let background = hog(r"%R%\miner\svc.exe", "svc.exe", 11, SampleKind::Background);
    assert_eq!(background.fired("app.hidden_hog"), None);
}

const CHROME: &str = r"C:\Program Files\Google\Chrome\Application\chrome.exe";

#[test]
fn browser_debug_fires_for_the_default_profile_and_odd_extensions() {
    let unknown = proc(10, "unknown.exe", Some(r"~\Downloads\unknown.exe"));
    let chrome = proc(11, "chrome.exe", Some(CHROME))
        .cmd(&format!("{CHROME} --remote-debugging-port=9222"))
        .child_of(&unknown);
    let bench = once(&[unknown, chrome]);
    assert_eq!(bench.fired("app.browser_debug"), Some(Severity::High));
    let extension = proc(11, "chrome.exe", Some(CHROME))
        .cmd(r"chrome.exe --user-data-dir=%L%\Temp\profile --load-extension=~\Downloads\x");
    assert_eq!(
        once(&[extension]).fired("app.browser_debug"),
        Some(Severity::Medium)
    );
    let default =
        proc(11, "chrome.exe", Some(CHROME)).cmd(r"chrome.exe --load-extension=~\Downloads\x");
    assert_eq!(
        once(&[default]).fired("app.browser_debug"),
        Some(Severity::High)
    );
}

#[test]
fn browser_debug_stays_quiet_for_automation_profiles_and_plain_browsers() {
    let playwright = proc(11, "chrome.exe", Some(CHROME))
        .cmd(r"chrome.exe --user-data-dir=%L%\Temp\playwright_chromiumdev_profile-x --remote-debugging-pipe");
    assert_eq!(once(&[playwright]).fired("app.browser_debug"), None);
    let plain = proc(11, "chrome.exe", Some(CHROME)).cmd("chrome.exe --no-startup-window");
    assert_eq!(once(&[plain]).fired("app.browser_debug"), None);
}

#[test]
fn remote_access_is_medium_from_downloads_and_low_when_installed() {
    let anydesk = proc(10, "AnyDesk.exe", Some(r"~\Downloads\AnyDesk.exe"));
    assert_eq!(
        once(&[anydesk]).fired("app.remote_access"),
        Some(Severity::Medium)
    );
    // Verified and installed, but first seen just now: Medium (the support-scam case).
    let teamviewer = proc(
        10,
        "TeamViewer.exe",
        Some(r"C:\Program Files\TeamViewer\TeamViewer.exe"),
    );
    assert_eq!(
        once(std::slice::from_ref(&teamviewer)).fired("app.remote_access"),
        Some(Severity::Medium)
    );
    // The same tool seen two days ago is just an installed tool.
    let mut bench = Bench::new();
    let canon =
        crate::watch::places::canon_str(&demo(r"C:\Program Files\TeamViewer\TeamViewer.exe"), true);
    let two_days_ago = crate::watch::memory::ms(crate::watch::fixtures::at(0)) - 2 * 86_400_000;
    bench.watch.mem_mut().exe_seen.insert(canon, two_days_ago);
    bench.sample(0, &[teamviewer]);
    assert_eq!(bench.fired("app.remote_access"), Some(Severity::Low));
}

#[test]
fn a_chromium_profile_directory_is_still_the_default_profile() {
    let launch = proc(11, "chrome.exe", Some(CHROME))
        .cmd(r#"chrome.exe --remote-debugging-port=9222 --profile-directory="Default""#);
    assert_eq!(
        once(&[launch]).fired("app.browser_debug"),
        Some(Severity::High)
    );
    let firefox = proc(
        12,
        "firefox.exe",
        Some(r"C:\Program Files\Mozilla Firefox\firefox.exe"),
    )
    .cmd(r"firefox.exe -profile C:\x\p --remote-debugging-port=9222");
    assert_eq!(once(&[firefox]).fired("app.browser_debug"), None);
}

#[test]
fn time_in_the_tray_is_not_counted_as_busy_time() {
    // Two busy visible minutes, then an hour of background samples, then visible again.
    let exe = r"%R%\x\miner.exe";
    let busy = proc(10, "miner.exe", Some(exe)).cpu(95.0);
    let mut bench = Bench::new();
    for secs in (0..=120).step_by(5) {
        bench.sample(secs, std::slice::from_ref(&busy));
    }
    bench.kind = SampleKind::Background;
    for secs in (150..=3720).step_by(30) {
        bench.sample(secs, std::slice::from_ref(&busy));
    }
    bench.kind = SampleKind::Full;
    bench.sample(3725, std::slice::from_ref(&busy));
    assert_eq!(bench.fired("app.hidden_hog"), None);
}

fn gone(exe: &str, name: &str, sibling: bool) -> Bench {
    let mut bench = Bench::new();
    let canon = crate::watch::places::canon_str(&demo(exe), true);
    let meta = ExeMeta {
        created_ms: None,
        exists: Some(false),
        sibling,
        checked_ms: 0,
    };
    bench.watch.mem_mut().meta.insert(canon, meta);
    bench.sample(0, &[proc(10, name, Some(exe))]);
    bench
}

#[test]
fn exe_gone_fires_when_the_file_is_gone_without_a_newer_version() {
    assert_eq!(
        gone(r"%R%\x\agent.exe", "agent.exe", false).fired("app.exe_gone"),
        Some(Severity::Medium)
    );
}

#[test]
fn exe_gone_stays_quiet_for_updates_build_output_and_system_files() {
    let chrome = r"%L%\Google\Chrome\Application\131.0.1\chrome.exe";
    assert_eq!(gone(chrome, "chrome.exe", true).fired("app.exe_gone"), None);
    assert_eq!(
        gone(r"~\src\app\target\debug\app.exe", "app.exe", false).fired("app.exe_gone"),
        None
    );
    assert_eq!(
        gone(r"C:\Windows\System32\x.exe", "x.exe", false).fired("app.exe_gone"),
        None
    );
}
