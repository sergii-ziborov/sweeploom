//! Files touched: counts and roots only, never names; the 10-minute memory of batches.

use std::path::PathBuf;

use sweeploom_procio::OpenKind;

use super::super::super::fixtures::{at, hit};
use super::*;

fn file(path: &str, write: bool) -> OpenFile {
    OpenFile {
        path: PathBuf::from(path),
        kind: OpenKind::File,
        read: !write,
        write,
    }
}

#[test]
fn roots_come_from_the_path_text_alone() {
    assert_eq!(root_of(r"e:\setup\run.js", true).as_deref(), Some("e:"));
    assert_eq!(
        root_of(r"\\nas\share\x", true).as_deref(),
        Some(r"\\nas\share")
    );
    assert_eq!(root_of("relative", true), None);
    assert_eq!(
        root_of("/media/Stick/a.txt", false).as_deref(),
        Some("/media/Stick")
    );
    assert_eq!(
        root_of("/run/media/me/Stick/a", false).as_deref(),
        Some("/run/media/me/Stick")
    );
    assert_eq!(
        root_of("/Volumes/USB/a", false).as_deref(),
        Some("/Volumes/USB")
    );
    assert_eq!(root_of("/home/me/a", false), None);
    assert_eq!(root_of("/media/", false), None);
    let places = Places::demo();
    assert!(candidate("e:", &places));
    assert!(
        !candidate("c:", &places),
        "the system drive is never removable"
    );
    assert!(
        !candidate(r"\\nas\share", &places),
        "shares are not escalators in v1"
    );
}

#[test]
fn a_batch_keeps_counts_and_at_most_four_roots_never_names() {
    let places = Places::demo();
    let mut items = vec![
        hit(r"~\Desktop\a.docx", false),
        hit(r"~\Desktop\b.docx", false),
        hit(r"~\Desktop\b.docx", false),
        hit(r"~\Pictures\c.jpg", true),
        hit(r"C:\Windows\system32\x.dll", false),
    ];
    for letter in ['e', 'f', 'g', 'h', 'i'] {
        items.push(file(&format!(r"{letter}:\data\one.bin"), false));
    }
    items.push(file(r"E:\data\two.bin", false));
    let touched = extra(&items, &places);
    assert_eq!((touched.docs_read, touched.docs_write), (2, 1));
    assert_eq!(touched.removable.len(), 4);
    assert_eq!(touched.removable[0], ("e:".to_owned(), 2));
    let text = format!("{touched:?}");
    assert!(
        !text.contains("docx") && !text.contains("one.bin"),
        "{text}"
    );
}

#[test]
fn seen_remembers_ten_minutes_and_roots_two() {
    let mut seen = Seen::default();
    let touched = |read, roots: &[(&str, u16)]| Touched {
        docs_read: read,
        docs_write: 0,
        removable: roots.iter().map(|(r, n)| ((*r).to_owned(), *n)).collect(),
    };
    seen.add("app", touched(12, &[("e:", 3)]), at(0));
    seen.add("app", touched(4, &[("e:", 5), ("f:", 1)]), at(300));
    assert_eq!(seen.docs_read("app", at(400)), 12);
    assert_eq!(
        seen.docs_read("app", at(700)),
        4,
        "the first batch is over 10 min old"
    );
    assert_eq!(
        seen.roots("app", at(400)),
        vec![("e:".to_owned(), 5), ("f:".to_owned(), 1)]
    );
    assert!(
        seen.roots("app", at(500)).is_empty(),
        "roots count for 2 min"
    );
    assert_eq!(seen.all_roots().count(), 3);
    seen.prune(at(1000));
    assert_eq!(seen.docs_read("app", at(1000)), 0);
    seen.add("app", touched(1, &[]), at(1000));
    seen.clear();
    assert_eq!(seen.docs_write("app", at(1000)), 0);
    assert_eq!(
        on_any(r"e:\a\b", &["e:".to_owned()], '\\').as_deref(),
        Some("e:")
    );
    assert!(old(at(700), at(0), WINDOW) && !old(at(600), at(0), WINDOW));
}
