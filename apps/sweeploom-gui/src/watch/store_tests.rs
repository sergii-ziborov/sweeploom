use std::time::{Duration, Instant};

use super::*;
use crate::watch::finding::Finding;
use crate::watch::fixtures::at;

fn scratch(name: &str) -> PathBuf {
    let dir = std::env::temp_dir().join(format!(
        "sweeploom-watch-store-{name}-{}",
        std::process::id()
    ));
    let _ = std::fs::remove_dir_all(&dir);
    std::fs::create_dir_all(&dir).expect("scratch dir");
    dir.join("watch.json")
}

fn sample_book() -> Book {
    let mut book = Book::default();
    let mut finding = Finding::unknown(
        "file.hosts",
        Severity::Medium,
        "hosts".to_owned(),
        "The hosts file changed".to_owned(),
    )
    .evidence("1:2", "Added: 1.2.3.4 bank.example --token=abc".to_owned());
    finding.actor_key = "unknown".to_owned();
    let id = book.fold(finding, at(0)).expect("new");
    book.dismiss(id, at(5));
    book.disabled.insert("net.raw_ip");
    book.mutes.push((
        Mute::RuleApp(
            by_id("net.beacon").expect("rule"),
            r"c:\x\app-*\x.exe".to_owned(),
        ),
        "x.exe".to_owned(),
    ));
    book.mutes
        .push((Mute::App("y".to_owned()), "y.exe".to_owned()));
    book
}

#[test]
fn a_book_survives_a_round_trip_through_disk() {
    let path = scratch("round");
    let mut file = StoredFile {
        version: VERSION,
        ..StoredFile::default()
    };
    book_out(&sample_book(), &mut file);
    file.exe_seen
        .insert(r"c:\x.exe".to_owned(), 1_765_300_000_000);
    Store::new(path.clone()).save_now(&file);
    let text = std::fs::read_to_string(&path).expect("written");
    assert!(!text.contains("abc"), "evidence is redacted on disk");
    let (mut back, note) = load(&path);
    assert!(note.is_none());
    let mut book = Book::default();
    assert_eq!(book_in(&mut back, &mut book), 0);
    assert_eq!(book.alerts.len(), 1);
    let alert = &book.alerts[0];
    assert_eq!(alert.rule.id, "file.hosts");
    assert!(matches!(
        alert.state,
        AlertState::Dismissed {
            severity: Severity::Medium,
            ..
        }
    ));
    assert_eq!(book.actor_key(alert.id), "unknown");
    assert!(book.disabled.contains("net.raw_ip"));
    assert_eq!(book.mutes.len(), 2);
    assert_eq!(back.exe_seen.get(r"c:\x.exe"), Some(&1_765_300_000_000));
    let _ = std::fs::remove_dir_all(path.parent().expect("dir"));
}

#[test]
fn unknown_rule_ids_are_dropped_on_load_and_counted() {
    let mut file = StoredFile {
        version: VERSION,
        ..StoredFile::default()
    };
    book_out(&sample_book(), &mut file);
    file.alerts[0].rule = "net.renamed".to_owned();
    file.disabled.push("app.gone".to_owned());
    file.mutes.push(StoredMute {
        rule: Some("x.y".to_owned()),
        app: "a".to_owned(),
        label: String::new(),
    });
    let mut book = Book::default();
    assert_eq!(book_in(&mut file, &mut book), 3);
    assert!(book.alerts.is_empty());
    assert_eq!(book.mutes.len(), 2);
}

#[test]
fn a_corrupt_or_unknown_version_file_is_set_aside() {
    for (name, body) in [("corrupt", "{ not json"), ("version", r#"{"version": 99}"#)] {
        let path = scratch(name);
        std::fs::write(&path, body).expect("write");
        let (file, note) = load(&path);
        assert!(file.alerts.is_empty());
        assert_eq!(note, Some(io::BAD_NOTE));
        assert!(!path.exists());
        assert!(path.with_extension("json.bad").exists());
        let _ = std::fs::remove_dir_all(path.parent().expect("dir"));
    }
    let (_, note) = load(
        &std::env::temp_dir()
            .join("sweeploom-watch-missing")
            .join("watch.json"),
    );
    assert!(note.is_none(), "a missing file is a fresh start");
}

#[test]
fn a_file_that_cannot_be_read_is_not_a_fresh_start() {
    // A directory where the file should be stands in for a locked file.
    let path = scratch("locked");
    std::fs::create_dir_all(&path).expect("dir");
    let (file, note) = load(&path);
    assert!(file.alerts.is_empty());
    assert_eq!(note, Some(io::LOCKED_NOTE));
    assert!(path.exists(), "the file is left alone");
    let _ = std::fs::remove_dir_all(path.parent().expect("dir"));
}

#[test]
fn saves_are_debounced_to_thirty_seconds() {
    let path = scratch("debounce");
    let mut store = Store::new(path.clone());
    let t0 = Instant::now();
    assert!(store.due(t0));
    store.save_async(
        StoredFile {
            version: VERSION,
            ..StoredFile::default()
        },
        t0,
    );
    assert!(!store.due(t0 + Duration::from_secs(10)));
    store.save_now(&StoredFile {
        version: VERSION,
        ..StoredFile::default()
    });
    assert!(path.exists());
    assert!(!path.with_extension("json.tmp").exists());
    let later = Instant::now() + Duration::from_secs(31);
    assert!(store.due(later));
    let _ = std::fs::remove_dir_all(path.parent().expect("dir"));
}

#[test]
fn origins_polls_and_decoded_commands_survive_a_round_trip() {
    let mut book = Book::default();
    for alert in crate::watch::demo_agents::alerts(None) {
        book.keys.insert(alert.id, format!("key-{:?}", alert.id));
        book.alerts.push(alert);
    }
    let mut file = StoredFile {
        version: VERSION,
        ..StoredFile::default()
    };
    book_out(&book, &mut file);
    let text = serde_json::to_string(&file).expect("json");
    let mut back: StoredFile = serde_json::from_str(&text).expect("parse");
    let mut again = Book::default();
    assert_eq!(book_in(&mut back, &mut again), 0);
    assert_eq!(again.alerts.len(), book.alerts.len());
    for alert in &book.alerts {
        let twin = (again.alerts.iter())
            .find(|other| {
                let pid = |a: &Alert| a.card.as_ref().map(|card| card.pid);
                other.title == alert.title && pid(other) == pid(alert)
            })
            .expect("kept");
        assert_eq!(twin.origin, alert.origin, "{}", alert.title);
        assert_eq!(twin.poll, alert.poll, "{}", alert.title);
        assert_eq!(twin.severity, alert.severity, "{}", alert.title);
    }
    let decoded = (again.alerts.iter()).find_map(|a| a.card.as_ref()?.decoded.clone());
    assert!(decoded.is_some_and(|text| text.contains("mcp.mjs")));
}
