//! `watch-w2.json`: round trip, caps, corruption, Clear, and no raw hardware address.

use std::time::UNIX_EPOCH;

use sweeploom_watchos::wifi::{Backend, Pmf, Security};

use super::super::super::wifi::{Cause, DisconnectFact, WifiFacts};
use super::super::baseline::{ActorBase, MetricBase};
use super::super::{Activity, Metric};
use super::*;

fn temp_dir(name: &str) -> PathBuf {
    let dir = std::env::temp_dir().join(format!("sweeploom-w2-{name}-{}", std::process::id()));
    let _ = std::fs::remove_dir_all(&dir);
    std::fs::create_dir_all(&dir).expect("temp dir");
    dir
}

fn facts() -> WifiFacts {
    WifiFacts {
        ssid: Some("HomeNet".into()),
        iface: "wlan0".into(),
        backend: Some(Backend::LinuxNl80211),
        bssid_before: Some("02:00:00:00:00:01".into()),
        before_local: true,
        bssid_after: Some("02:00:00:00:00:02".into()),
        security_before: Some(Security::Wpa3Personal),
        security_after: Some(Security::Wpa2Personal),
        pmf: Pmf::Off,
        pmf_from: "our association request",
        disconnects: vec![DisconnectFact {
            at: UNIX_EPOCH + std::time::Duration::from_secs(1_800_000_000),
            cause: Cause::ApFrames,
            reason: Some(7),
            signal: Some(80),
            frames: 4,
        }],
        hidden: vec![],
    }
}

fn base(seen_ms: u64) -> ActorBase {
    let mut actor = ActorBase {
        seen_ms,
        ..ActorBase::default()
    };
    for metric in Metric::ALL {
        let mut buckets = MetricBase::default();
        for (n, bucket) in buckets.iter_mut().enumerate() {
            bucket.update(1.0 + n as f32, seen_ms);
        }
        actor.m.insert(metric, buckets);
    }
    actor
}

/// Six hex pairs joined by colons, the shape of a full hardware address.
fn has_full_mac(text: &str) -> bool {
    let bytes = text.as_bytes();
    (0..bytes.len().saturating_sub(16)).any(|at| {
        (0..6).all(|k| {
            let p = at + 3 * k;
            bytes[p].is_ascii_hexdigit()
                && bytes[p + 1].is_ascii_hexdigit()
                && (k == 5 || bytes[p + 2] == b':')
        })
    })
}

#[test]
fn the_file_round_trips_and_holds_no_full_address() {
    let mut file = FileV1::default();
    file.baselines.insert(r"c:\apps\foo.exe".into(), base(5));
    file.snoozes.insert(r"c:\apps\foo.exe|write".into(), 99);
    file.usb_seen.insert("9f3a".into(), 1);
    file.facts
        .insert("00000000000000aa".into(), FactsFile::from_facts(&facts()));
    let bytes = encode(&mut file);
    let text = String::from_utf8(bytes.clone()).expect("utf-8");
    assert!(!has_full_mac(&text), "{text}");
    assert!(has_full_mac("x 02:00:00:00:00:01 y"));
    let back: FileV1 = serde_json::from_slice(&bytes).expect("parses");
    assert_eq!(back, file);
    let restored = back.facts["00000000000000aa"].to_facts();
    assert_eq!(restored.bssid_before.as_deref(), Some("02:00:00:…"));
    assert_eq!(restored.security_before, Some(Security::Wpa3Personal));
    assert_eq!(restored.disconnects[0].cause, Cause::ApFrames);
}

#[test]
fn caps_keep_the_newest_and_the_file_under_512_kib() {
    let mut file = FileV1::default();
    for n in 0..400_u64 {
        file.baselines.insert(
            format!(r"c:\users\demo\appdata\local\app-{n:04}\foo.exe"),
            base(n),
        );
    }
    for n in 0..2100_u64 {
        file.usb_seen.insert(format!("{n:016x}"), n);
    }
    let bytes = encode(&mut file);
    assert!(bytes.len() <= MAX_BYTES, "{} bytes", bytes.len());
    assert!(file.baselines.len() <= MAX_BASELINES);
    assert!(
        file.baselines.keys().any(|k| k.contains("app-0399")),
        "the newest stay"
    );
    assert_eq!(file.usb_seen.len(), super::super::usb::MAX_SEEN);
}

#[test]
fn a_corrupt_file_is_kept_as_bad_and_learning_starts_over() {
    let dir = temp_dir("bad");
    std::fs::write(dir.join(NAME), b"{ not json").expect("write");
    let activity = Activity::new(Some(&dir));
    assert_eq!(activity.status_line().as_deref(), Some(BAD_NOTE));
    assert!(dir.join("watch-w2.json.bad").exists());
    std::fs::write(dir.join(NAME), br#"{"version": 99}"#).expect("write");
    let (_, note) = load(&dir.join(NAME));
    assert_eq!(note, Some(BAD_NOTE), "a newer file is not read");
    let _ = std::fs::remove_dir_all(&dir);
}

#[test]
fn clear_keeps_settings_and_snoozes_and_the_state_survives_a_restart() {
    let dir = temp_dir("clear");
    let mut activity = Activity::new(Some(&dir));
    activity.settings_mut().horizon_min = 4;
    let later = UNIX_EPOCH + std::time::Duration::from_secs(4_000_000_000);
    activity.snooze(r"c:\a.exe", Metric::Write, later);
    activity.brain.bases.get_mut(r"c:\a.exe", Metric::Write, 1);
    activity.usb.seen.insert("k".into(), 1);
    activity.flush();
    let again = Activity::new(Some(&dir));
    assert_eq!(again.settings().horizon_min, 4);
    assert!(again.brain.bases.get(r"c:\a.exe", Metric::Write).is_some());
    assert_eq!(again.usb.seen.len(), 1);
    let mut again = again;
    again.clear();
    again.flush();
    let cleared = Activity::new(Some(&dir));
    assert_eq!(cleared.settings().horizon_min, 4, "settings stay");
    assert!(
        cleared.snoozes.contains_key(r"c:\a.exe|write"),
        "snoozes stay"
    );
    assert!(cleared.brain.bases.map.is_empty() && cleared.usb.seen.is_empty());
    let _ = std::fs::remove_dir_all(&dir);
}
