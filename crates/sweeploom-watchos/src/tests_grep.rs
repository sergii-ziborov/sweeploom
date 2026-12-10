//! The crate never changes a network or a privilege: no call that would, and no `setcap`, anywhere
//! in its source. Comment lines are skipped, so documentation may name what the crate never does.

use std::fs;
use std::path::Path;

fn sources(dir: &Path, out: &mut Vec<(String, String)>) {
    for entry in fs::read_dir(dir).expect("source dir").flatten() {
        let path = entry.path();
        if path.is_dir() {
            sources(&path, out);
        } else if path.extension().is_some_and(|ext| ext == "rs") {
            let name = path
                .file_name()
                .map(|n| n.to_string_lossy().into_owned())
                .unwrap_or_default();
            out.push((name, fs::read_to_string(&path).expect("readable source")));
        }
    }
}

#[test]
fn no_source_calls_anything_that_changes_wifi_state_or_privileges() {
    // Built from pieces so this file does not contain what it searches for.
    let banned: Vec<String> = [
        ("Wlan", "Connect"),
        ("Wlan", "Disconnect"),
        ("Wlan", "Scan"),
        ("Wlan", "SetInterface"),
        ("TRIGGER", "_SCAN"),
        ("SET", "_INTERFACE"),
        ("associate", "ToNetwork"),
        ("disas", "sociate("),
        ("scanFor", "Networks"),
        ("set", "cap"),
    ]
    .iter()
    .map(|(a, b)| format!("{a}{b}"))
    .collect();
    let mut files = Vec::new();
    sources(
        &Path::new(env!("CARGO_MANIFEST_DIR")).join("src"),
        &mut files,
    );
    assert!(files.len() >= 8, "found {} sources", files.len());
    for (name, text) in files {
        if name == "tests_grep.rs" {
            continue;
        }
        for (number, line) in text.lines().enumerate() {
            if line.trim_start().starts_with("//") {
                continue;
            }
            for word in &banned {
                assert!(
                    !line.contains(word.as_str()),
                    "{name}:{} mentions {word}",
                    number + 1
                );
            }
        }
    }
}
