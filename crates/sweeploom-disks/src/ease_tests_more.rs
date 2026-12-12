//! More tests of the space classification: Cleanup hints, categories and parents.

use super::*;

fn hints() -> Hints {
    Hints::new(vec![
        (
            PathBuf::from("C:\\Users\\me\\Projects"),
            C::Review,
            "Cleanup: project".into(),
        ),
        (
            PathBuf::from("C:\\Users\\me\\Projects\\app\\target"),
            C::Easy,
            "Cleanup: generated build output".into(),
        ),
        (
            PathBuf::from("C:\\Windows\\WinSxS"),
            C::Easy,
            "wrong".into(),
        ),
        (PathBuf::from("C:\\Windows"), C::Easy, "wrong".into()),
    ])
}

fn with_hints(path: &str, category: PathCategory) -> Verdict {
    classify(Path::new(path), category, &hints(), &windows(), None)
}

#[test]
fn hard_keep_beats_a_cleanup_hint() {
    for path in ["C:\\Windows\\WinSxS", "C:\\Windows\\WinSxS\\x\\y"] {
        let found = with_hints(path, PathCategory::Unknown);
        assert_eq!((found.class, found.source), (SYSTEM, S::HardRule), "{path}");
    }
}

#[test]
fn the_deepest_hint_wins_and_covers_what_is_below() {
    let up = with_hints("C:\\Users\\me\\Projects\\app", PathCategory::Unknown);
    assert_eq!((up.class, up.source), (C::Review, S::Cleanup));
    let deep = with_hints(
        "C:\\Users\\me\\Projects\\app\\target\\debug",
        PathCategory::Unknown,
    );
    assert_eq!((deep.class, deep.source), (C::Easy, S::Cleanup));
    assert_eq!(deep.reason, "Cleanup: generated build output");
    let sibling = with_hints("C:\\Users\\me\\Projects2", PathCategory::Unknown);
    assert_eq!(sibling.source, S::Default);
}

#[test]
fn a_hint_beats_a_rule_and_a_category() {
    let found = with_hints("C:\\Users\\me\\Projects\\Documents", PathCategory::UserData);
    assert_eq!((found.class, found.source), (C::Review, S::Cleanup));
}

#[test]
fn lookups_fold_case_and_trailing_separators() {
    let hints = hints();
    assert!(
        hints
            .lookup(Path::new("c:\\users\\ME\\projects\\"))
            .is_some()
    );
    assert!(
        hints
            .lookup(Path::new("C:/Users/me/Projects/app"))
            .is_some()
    );
    assert!(hints.lookup(Path::new("C:\\Users\\me")).is_none());
    assert_eq!((hints.len(), hints.is_empty()), (4, false));
    assert!(Hints::default().lookup(Path::new("C:\\")).is_none());
    assert!(Hints::default().is_empty());
}

#[test]
fn the_last_hint_for_one_path_wins() {
    let path = PathBuf::from("C:\\x");
    let hints = Hints::new(vec![
        (path.clone(), C::Easy, "first".into()),
        (path.clone(), C::Review, "second".into()),
    ]);
    assert_eq!(
        hints.lookup(&path).map(|hint| hint.2.as_str()),
        Some("second")
    );
}

#[test]
fn categories_map_when_no_rule_applies() {
    let ctx = windows();
    let by = |category| {
        classify(
            Path::new("D:\\Work\\x"),
            category,
            &Hints::default(),
            &ctx,
            None,
        )
    };
    for category in [
        PathCategory::Generated,
        PathCategory::Dependencies,
        PathCategory::Cache,
    ] {
        let found = by(category);
        assert_eq!((found.class, found.source), (C::Easy, S::Category));
    }
    for category in [PathCategory::UserData, PathCategory::Source] {
        let found = by(category);
        assert_eq!((found.class, found.source), (YOURS, S::Category));
    }
    assert_eq!(by(PathCategory::Unknown).source, S::Default);
}

#[test]
fn a_rule_beats_the_category_of_the_same_folder() {
    // Docker is a Cache by name, but the rule asks the user to look first.
    let found = classify(
        Path::new("C:\\Users\\me\\AppData\\Local\\Docker"),
        PathCategory::Cache,
        &Hints::default(),
        &windows(),
        None,
    );
    assert_eq!((found.class, found.source), (C::Review, S::Rule));
}

#[test]
fn children_inherit_the_parent_unless_they_match_themselves() {
    let ctx = windows();
    let parent = plain(&ctx, "C:\\Users\\me\\Downloads");
    let child = classify(
        Path::new("C:\\Users\\me\\Downloads\\setup"),
        PathCategory::Unknown,
        &Hints::default(),
        &ctx,
        Some(&parent),
    );
    assert_eq!((child.class, child.source), (C::Review, S::Parent));
    assert_eq!(child.reason, parent.reason);
    // A build folder inside a Keep folder is still easy to delete.
    let docs = plain(&ctx, "C:\\Users\\me\\Documents");
    let target = classify(
        Path::new("C:\\Users\\me\\Documents\\src\\app\\target"),
        PathCategory::Generated,
        &Hints::default(),
        &ctx,
        Some(&docs),
    );
    assert_eq!((target.class, target.source), (C::Easy, S::Category));
}

#[test]
fn nothing_known_means_review() {
    let found = plain(&windows(), "D:\\Mystery");
    assert_eq!(found.class, C::Review);
    assert_eq!(found.source, S::Default);
    assert_eq!(found.reason, "Not recognized. Check before deleting.");
}

#[test]
fn well_known_package_caches_are_easy() {
    for path in [
        "C:\\Users\\me\\AppData\\Local\\npm-cache",
        "C:\\Users\\me\\AppData\\Local\\npm-cache\\_cacache",
    ] {
        assert_eq!(plain(&windows(), path).class, C::Easy, "{path}");
    }
}
