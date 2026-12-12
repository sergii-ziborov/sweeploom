//! Fixture alerts of Watch 2 for the shots and the demo list (C.3 of the spec). Paths are under
//! `C:\Users\demo\` and `E:\`, addresses are `02:00:00:...`, networks are `HomeNet`.
//! The Wi-Fi alerts come from the real judge on scripted events; the activity charts and the
//! network cards go where the detail reads them.

use std::time::{Duration, SystemTime};

use sweeploom_watchos::wifi::{Event, Frame, Mac, Pmf, Security, Ssid, Stamped};

use super::activity::{Metric, Series, shown};
use super::book::Book;
use super::finding::{BLIND_RENAMES, Finding};
use super::types::{Actor, Alert, Severity};

const AP: Mac = Mac([0x02, 0, 0, 0, 0, 0x01]);
const OWN: Mac = Mac([0x02, 0, 0, 0, 0, 0x0a]);
const TWIN: Mac = Mac([0x06, 0, 0, 0, 0, 0x77]);

fn app(
    rule: &'static str,
    severity: Severity,
    exe: &str,
    metric: &str,
    title: &str,
    text: &str,
) -> Finding {
    let name = exe.rsplit('\\').next().unwrap_or(exe).to_owned();
    let mut f = Finding::unknown(rule, severity, metric.to_owned(), title.to_owned())
        .evidence("1", text.to_owned());
    f.actor = Actor {
        name: name.clone(),
        exe: Some(exe.into()),
    };
    f.actor_key = format!("demo|{}", name.to_lowercase());
    f.blind.clear();
    f
}

fn series(now: SystemTime, base: f32, peak: f32) -> Series {
    let end = now
        .duration_since(SystemTime::UNIX_EPOCH)
        .map_or(0.0, |d| d.as_secs_f64());
    let points = (0..60)
        .map(|i| {
            let wobble = (i as f32 * 0.7).sin() * base * 0.2;
            let x = if i >= 57 {
                peak * (0.8 + 0.1 * (i - 57) as f32)
            } else {
                base + wobble
            };
            (end - f64::from(59 - i) * 30.0, x)
        })
        .collect();
    Series {
        points,
        typical: base,
        band: (base * 0.6, base * 1.6),
        line: base * 5.0,
    }
}

fn activity(now: SystemTime) -> Vec<(Finding, Option<(Metric, Series)>)> {
    let spike = app(
        "app.spike",
        Severity::High,
        r"C:\Users\demo\AppData\Local\BackupHelper\backup-helper.exe",
        "write",
        "backup-helper.exe: write jumped to 182 MB/s (31x its usual)",
        "write averaged 182 MB/s over 30 s; usual at this time of day 5.9 MB/s (z 7.4); 214 documents open for writing (ransomware shape); one sample every 5 s",
    )
    .blind(BLIND_RENAMES);
    let trend = app(
        "app.trend",
        Severity::Medium,
        r"E:\tools\sync.exe",
        "up",
        "sync.exe: upload is climbing and may spike within about 2 min",
        r"upload rose to 3.1 MB/s over the last 5 min; usual 0.2 MB/s, a spike would be 4.0 MB/s; runs from a removable drive (E:\ USB stick)",
    );
    let usb = app(
        "app.usb_exec",
        Severity::High,
        r"C:\Windows\System32\wscript.exe",
        r"E:\setup\run.js",
        r"wscript.exe started from a removable drive (E:\ USB stick)",
        r"wscript.exe ran the script E:\setup\run.js: first time this file was seen on this drive; 40 s after the drive was plugged in",
    );
    vec![
        (spike, Some((Metric::Write, series(now, 5.9, 182.0)))),
        (trend, Some((Metric::Up, series(now, 0.2, 3.1)))),
        (usb, None),
    ]
}

fn at(now: SystemTime, ago: u64, event: Event) -> Stamped {
    Stamped {
        at: now - Duration::from_secs(ago),
        event,
    }
}

fn connected(bssid: Mac, security: Security, pmf: Pmf) -> Event {
    Event::Connected {
        iface: "wlan0".to_owned(),
        ssid: Some(Ssid(b"HomeNet".to_vec())),
        bssid: Some(bssid),
        security,
        pmf,
    }
}

/// Linux: four AP deauthentications, reason 7, PMF Off; then a WPA2 twin of a WPA3 network.
fn wifi_events(now: SystemTime) -> Vec<Stamped> {
    let status =
        sweeploom_watchos::wifi::Status::Listening(sweeploom_watchos::wifi::Backend::LinuxNl80211);
    let mut out = vec![
        at(now, 4_000, Event::Status(status)),
        at(
            now,
            4_000,
            Event::Own {
                iface: "wlan0".to_owned(),
                mac: OWN,
            },
        ),
        at(now, 3_990, connected(AP, Security::Wpa2Personal, Pmf::Off)),
    ];
    for ago in [3_900, 3_800, 3_700, 3_540] {
        let frame = Event::Mgmt {
            iface: "wlan0".to_owned(),
            frame: Frame::Deauth,
            sa: AP,
            da: OWN,
            bssid: AP,
            reason: Some(7),
            protected: false,
            unprotected_dropped: false,
            monitor: false,
        };
        out.push(at(now, ago, frame));
        let gone = Event::Disconnected {
            iface: "wlan0".to_owned(),
            bssid: Some(AP),
            by_ap: Some(true),
            reason: Some(7),
            os_code: None,
            os_text: None,
        };
        out.push(at(now, ago, gone));
        out.push(at(
            now,
            ago - 4,
            connected(AP, Security::Wpa2Personal, Pmf::Off),
        ));
    }
    for ago in [3_000, 2_000, 1_000] {
        out.push(at(
            now,
            ago,
            connected(AP, Security::Wpa3Personal, Pmf::Required),
        ));
        out.push(at(
            now,
            ago - 100,
            Event::Disconnected {
                iface: "wlan0".to_owned(),
                bssid: Some(AP),
                by_ap: Some(false),
                reason: Some(3),
                os_code: None,
                os_text: None,
            },
        ));
    }
    out.push(at(
        now,
        300,
        connected(AP, Security::Wpa3Personal, Pmf::Required),
    ));
    out.push(at(
        now,
        200,
        Event::Disconnected {
            iface: "wlan0".to_owned(),
            bssid: Some(AP),
            by_ap: Some(true),
            reason: Some(7),
            os_code: None,
            os_text: None,
        },
    ));
    out.push(at(
        now,
        180,
        connected(TWIN, Security::Wpa2Personal, Pmf::Off),
    ));
    out
}

/// The Watch 2 fixtures, merged into the W fixtures by shots_watch.
pub(crate) fn alerts(now: SystemTime) -> Vec<Alert> {
    let mut book = Book::default();
    let mut charts = Vec::new();
    for (finding, chart) in activity(now) {
        let id = book.fold(finding.clone(), now);
        if let (Some(id), Some((metric, series))) = (id, chart) {
            charts.push((id, (finding.actor_key, metric, series)));
        }
    }
    let mut facts = Vec::new();
    for (finding, card) in super::wifi::judge_list(&wifi_events(now), now) {
        if let Some(id) = book.fold(finding, now) {
            facts.push((id, card));
        }
    }
    shown(|s| {
        s.series.extend(charts);
        s.facts.extend(facts);
    });
    book.alerts.into_iter().collect()
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn the_fixtures_cover_the_shots_and_carry_their_cards() {
        let now = SystemTime::UNIX_EPOCH + Duration::from_secs(1_800_000_000);
        let alerts = alerts(now);
        let rules: Vec<&str> = alerts.iter().map(|a| a.rule.id).collect();
        for rule in ["app.spike", "app.trend", "app.usb_exec", "net.wifi_deauth"] {
            assert!(rules.contains(&rule), "{rule}: {rules:?}");
        }
        let targets: Vec<&str> = alerts.iter().map(|a| a.target.as_str()).collect();
        assert!(
            targets.contains(&"HomeNet#frames") && targets.contains(&"HomeNet#twin"),
            "{targets:?}"
        );
        let twin = alerts
            .iter()
            .find(|a| a.target == "HomeNet#twin")
            .expect("twin");
        assert_eq!(twin.severity, Severity::High);
        shown(|s| {
            assert!(s.facts.contains_key(&twin.id));
            assert_eq!(s.series.len(), 2);
        });
    }
}
