//! The crate keeps frames in memory only and never prints them.

use std::path::Path;

const OWN_TESTS: [&str; 4] = [
    "tests_privacy.rs",
    "tests_worker.rs",
    "tests_worker_more.rs",
    "tests_naive.rs",
];

/// Types whose derived `Debug` prints numbers and labels, never process data.
const DEBUG_OK: [&str; 18] = [
    "Config",
    "StoreKind",
    "ClearReason",
    "Snap",
    "Stats",
    "ScoreNote",
    "SessionScore",
    "HostAt",
    "HostNote",
    "Level",
    "FlowStamp",
    "SparkPoint",
    "EventKind",
    "Presence",
    "RecordKind",
    "FakeShape",
    "Evicted",
    "ChunkBuf",
];

fn sources() -> Vec<(String, String)> {
    let dir = Path::new(env!("CARGO_MANIFEST_DIR")).join("src");
    let mut out = Vec::new();
    for entry in std::fs::read_dir(dir).expect("src dir") {
        let path = entry.expect("entry").path();
        let name = path
            .file_name()
            .expect("name")
            .to_string_lossy()
            .into_owned();
        if name.ends_with(".rs") && !OWN_TESTS.contains(&name.as_str()) {
            out.push((name, std::fs::read_to_string(&path).expect("source")));
        }
    }
    out
}

fn has_word(text: &str, word: &str) -> bool {
    let ident = |c: char| c.is_alphanumeric() || c == '_';
    text.match_indices(word).any(|(at, _)| {
        let before = text[..at].chars().next_back();
        let after = text[at + word.len()..].chars().next();
        !before.is_some_and(ident) && !after.is_some_and(ident)
    })
}

#[test]
fn no_disk_no_serde_no_printing() {
    let banned = [
        concat!("std::", "fs"),
        concat!("Fi", "le"),
        concat!("Open", "Options"),
        concat!("ser", "de"),
        concat!("print", "ln!"),
        concat!("eprint", "ln!"),
        concat!("db", "g!"),
    ];
    for (name, text) in sources() {
        for word in banned {
            // Comments may name them; code may not.
            let code: String = text
                .lines()
                .filter(|line| !line.trim_start().starts_with("//"))
                .collect::<Vec<_>>()
                .join("\n");
            assert!(!has_word(&code, word), "{name} uses `{word}`");
        }
    }
}

#[test]
fn debug_is_derived_only_on_types_without_process_data() {
    for (name, text) in sources() {
        let lines: Vec<&str> = text.lines().collect();
        for (at, line) in lines.iter().enumerate() {
            let line = line.trim();
            assert!(
                !line.starts_with("impl") || !line.contains("Debug"),
                "{name} implements Debug by hand"
            );
            if !(line.starts_with("#[derive(") && line.contains("Debug")) {
                continue;
            }
            let item = lines[at + 1..]
                .iter()
                .map(|l| l.trim())
                .find(|l| !l.starts_with("#[") && !l.starts_with("///"))
                .unwrap_or_default();
            let kind = item
                .trim_start_matches("pub ")
                .trim_start_matches("pub(crate) ");
            let ty = kind
                .trim_start_matches("struct ")
                .trim_start_matches("enum ")
                .split(|c: char| !(c.is_alphanumeric() || c == '_'))
                .next()
                .unwrap_or_default();
            assert!(DEBUG_OK.contains(&ty), "{name}: `{ty}` derives Debug");
        }
    }
}
