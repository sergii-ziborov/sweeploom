use sweeploom_core::ProcessSnapshot;

use crate::watch::fixtures::{Bench, Build, out, out_bytes, proc};
use crate::watch::types::Severity;

const UNKNOWN: &str = r"C:\Program Files\Unknown\unknown.exe";

/// Connections that start at `starts` (seconds) and last one 5-s sample.
/// Samples run every 5 s from 0 to the last start plus 30 s.
fn beacons(exe: &str, name: &str, starts: &[u64]) -> Bench {
    let mut bench = Bench::new();
    let end = starts.iter().max().copied().unwrap_or(0) + 30;
    for secs in (0..=end).step_by(5) {
        let flows = starts
            .iter()
            .enumerate()
            .filter(|(_, start)| start.div_ceil(5) * 5 == secs)
            .map(|(n, _)| out(50000 + n as u16, "203.0.113.50:443", "c2.example.net"))
            .collect();
        bench.sample(secs, &[proc(10, name, Some(exe)).flows(flows)]);
    }
    bench
}

/// Beat `k` at 60 s spacing with up to 3 s of jitter.
fn beat(k: u64) -> u64 {
    60 + 60 * k + [0, 3, 1, 2, 0, 3, 2, 1, 3, 0, 2][k as usize % 11]
}

#[test]
fn beacon_fires_for_a_steady_rhythm_even_with_missed_beats() {
    let steady: Vec<u64> = (0..8).map(beat).collect();
    let bench = beacons(UNKNOWN, "unknown.exe", &steady);
    assert_eq!(bench.fired("net.beacon"), Some(Severity::Low));
    assert!(bench.alerts("net.beacon")[0].title.contains("about every"));
    let missed: Vec<u64> = [0, 1, 2, 3, 5, 7, 9, 10].iter().map(|k| beat(*k)).collect();
    assert_eq!(
        beacons(UNKNOWN, "unknown.exe", &missed).fired("net.beacon"),
        Some(Severity::Low)
    );
    let temp = beacons(r"%L%\Temp\x\beacon.exe", "beacon.exe", &steady);
    assert_eq!(temp.fired("net.beacon"), Some(Severity::Medium));
}

#[test]
fn beacon_stays_quiet_without_a_rhythm() {
    let mut random = vec![60];
    for gap in [20, 95, 40, 150, 30, 110, 60] {
        random.push(random.last().copied().unwrap_or(0) + gap);
    }
    assert_eq!(
        beacons(UNKNOWN, "unknown.exe", &random).fired("net.beacon"),
        None
    );
    let five: Vec<u64> = (0..5).map(beat).collect();
    assert_eq!(
        beacons(UNKNOWN, "unknown.exe", &five).fired("net.beacon"),
        None
    );
    let fast: Vec<u64> = (0..20).map(|k| 60 + 10 * k).collect();
    assert_eq!(
        beacons(UNKNOWN, "unknown.exe", &fast).fired("net.beacon"),
        None
    );
    let steady: Vec<u64> = (0..8).map(beat).collect();
    let chrome = r"C:\Program Files\Google\Chrome\Application\chrome.exe";
    assert_eq!(
        beacons(chrome, "chrome.exe", &steady).fired("net.beacon"),
        None
    );
    let mut long = Bench::new();
    let held =
        proc(10, "unknown.exe", Some(UNKNOWN)).flows(vec![out(50000, "203.0.113.50:443", "")]);
    long.sample(0, &[]);
    long.run(5, 600, &[held]);
    assert_eq!(long.fired("net.beacon"), None);
}

fn spread(exe: &str, name: &str, ips: impl Iterator<Item = String>) -> Bench {
    let flows = ips
        .enumerate()
        .map(|(n, ip)| out(40000 + n as u16, &ip, ""))
        .collect();
    let mut bench = Bench::new();
    bench.sample(0, &[]);
    bench.sample(5, &[proc(10, name, Some(exe)).flows(flows)]);
    bench
}

#[test]
fn fanout_fires_for_many_public_hosts_and_lateral_admin_ports() {
    let public = spread(
        UNKNOWN,
        "unknown.exe",
        (1..=55).map(|n| format!("203.0.113.{n}:443")),
    );
    assert_eq!(public.fired("net.fanout"), Some(Severity::Medium));
    let lateral = spread(
        UNKNOWN,
        "unknown.exe",
        (1..=12).map(|n| format!("192.168.1.{n}:445")),
    );
    assert_eq!(lateral.fired("net.fanout"), Some(Severity::High));
}

#[test]
fn fanout_stays_quiet_for_browsers_torrents_and_admin_tools() {
    let chrome = r"C:\Program Files\Google\Chrome\Application\chrome.exe";
    let ips = || (1..=200).map(|n| format!("198.51.{}.{}:443", n / 100, n % 100 + 1));
    assert_eq!(
        spread(chrome, "chrome.exe", ips()).fired("net.fanout"),
        None
    );
    let torrent = r"C:\Program Files\qBittorrent\qbittorrent.exe";
    assert_eq!(
        spread(torrent, "qbittorrent.exe", ips()).fired("net.fanout"),
        None
    );
    let nine = spread(
        UNKNOWN,
        "unknown.exe",
        (1..=9).map(|n| format!("192.168.1.{n}:445")),
    );
    assert_eq!(nine.fired("net.fanout"), None);
    let ssh = r"C:\Windows\System32\OpenSSH\ssh.exe";
    let hosts = spread(ssh, "ssh.exe", (1..=15).map(|n| format!("10.0.1.{n}:22")));
    assert_eq!(hosts.fired("net.fanout"), None);
}

fn uploader(exe: &str, name: &str, rx_mb: u64, tx_mb: u64) -> Vec<ProcessSnapshot> {
    // Cumulative counters over 60 s of 5-s samples.
    (0..=12)
        .map(|step| {
            let flow = out_bytes(
                50000,
                "203.0.113.9:443",
                rx_mb * 1_000_000 * step / 12,
                tx_mb * 1_000_000 * step / 12,
            );
            proc(10, name, Some(exe)).flows(vec![flow])
        })
        .collect()
}

fn upload(exe: &str, name: &str, rx_mb: u64, tx_mb: u64) -> Bench {
    let mut bench = Bench::new();
    for (step, process) in uploader(exe, name, rx_mb, tx_mb).into_iter().enumerate() {
        bench.sample(step as u64 * 5, &[process]);
    }
    bench
}

#[test]
fn upload_fires_for_a_large_one_way_transfer() {
    assert_eq!(
        upload(UNKNOWN, "unknown.exe", 2, 120).fired("net.upload"),
        Some(Severity::Low)
    );
}

#[test]
fn upload_stays_quiet_for_sync_balanced_traffic_and_no_byte_counts() {
    let onedrive = r"%L%\Microsoft\OneDrive\OneDrive.exe";
    assert_eq!(
        upload(onedrive, "OneDrive.exe", 2, 120).fired("net.upload"),
        None
    );
    assert_eq!(
        upload(UNKNOWN, "unknown.exe", 40, 120).fired("net.upload"),
        None
    );
    let mut blind = Bench::new();
    let flow = out(50000, "203.0.113.9:443", "");
    blind.run(
        0,
        60,
        &[proc(10, "unknown.exe", Some(UNKNOWN)).flows(vec![flow])],
    );
    assert_eq!(blind.fired("net.upload"), None);
}

#[test]
fn a_signed_known_app_poll_is_low_grouped_and_explained() {
    let steady: Vec<u64> = (0..8).map(beat).collect();
    let desktop = r"%L%\GitHubDesktop\app-3.4.9\GitHubDesktop.exe";
    let bench = beacons(desktop, "GitHubDesktop.exe", &steady);
    let alerts = bench.alerts("net.beacon");
    assert_eq!(alerts.len(), 1);
    assert_eq!(alerts[0].severity, Severity::Low);
    assert!(alerts[0].poll);
    assert!(
        alerts[0].title.contains("known app update/poll"),
        "{}",
        alerts[0].title
    );
    // The same app without a valid signature is no known poller.
    let fake = r"%L%\GitHubDesktop\unsigned\GitHubDesktop.exe";
    let bench = beacons(fake, "GitHubDesktop.exe", &steady);
    assert!(bench.alerts("net.beacon").iter().all(|alert| !alert.poll));
}

#[test]
fn a_tampered_copy_of_an_excused_app_beacons_at_the_usual_level() {
    let steady: Vec<u64> = (0..8).map(beat).collect();
    let real = r"%L%\Microsoft\OneDrive\OneDrive.exe";
    let signed = beacons(real, "OneDrive.exe", &steady);
    let alerts = signed.alerts("net.beacon");
    assert!(
        alerts.len() == 1 && alerts[0].poll,
        "a signed sync client polls"
    );
    // Same folder and name, no valid signature: the sync-app excuse is gone.
    let fake = r"%L%\Microsoft\OneDrive\unsigned\OneDrive.exe";
    let bench = beacons(fake, "OneDrive.exe", &steady);
    let alerts = bench.alerts("net.beacon");
    assert_eq!(alerts.len(), 1);
    assert!(!alerts[0].poll);
    assert!(alerts[0].title.contains("Repeated short connections"));
}
