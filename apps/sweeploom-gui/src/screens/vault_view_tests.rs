//! Tests of the pure list logic.

use super::*;
use sweeploom_vault::Health;

fn item(name: &str, title: &str, category: Category) -> ItemSummary {
    ItemSummary {
        name: name.into(),
        title: title.into(),
        category,
        subtitle: String::new(),
        tags: Vec::new(),
        favorite: false,
        modified_ms: 0,
        trashed: false,
        has_totp: false,
        urls: Vec::new(),
        fields: Vec::new(),
        non_secret: Vec::new(),
        targets: Vec::new(),
        sequence: None,
        health: Health::default(),
    }
}

fn sample() -> Vec<ItemSummary> {
    let mut github = item("github", "GitHub (work)", Category::Login);
    github.subtitle = "demo@example.com".into();
    github.tags = vec!["work".into()];
    github.favorite = true;
    let mut router = item("router", "Router admin", Category::Login);
    router.health.weak = true;
    router.urls = vec!["http://192.168.1.1".into()];
    let mut old = item("old", "Old forum", Category::Login);
    old.trashed = true;
    vec![
        github,
        router,
        item("wifi", "Home Wi-Fi", Category::Password),
        old,
    ]
}

#[test]
fn search_matches_title_subtitle_tags_and_urls_and_ands_the_terms() {
    let items = sample();
    let mut view = View::default();
    let usage = HashMap::new();
    view.query = "demo work".into();
    assert_eq!(visible(&items, &view, &usage), vec![0]);
    view.query = "192.168".into();
    assert_eq!(visible(&items, &view, &usage), vec![1]);
    view.query = "GITHUB router".into();
    assert!(visible(&items, &view, &usage).is_empty());
}

#[test]
fn filters_split_live_items_trash_favorites_and_attention() {
    let items = sample();
    let usage = HashMap::new();
    let mut view = View::default();
    assert_eq!(
        visible(&items, &view, &usage),
        vec![0, 2, 1],
        "A-Z, no trash"
    );
    view.filter = Filter::Trash;
    assert_eq!(visible(&items, &view, &usage), vec![3]);
    view.filter = Filter::Favorites;
    assert_eq!(visible(&items, &view, &usage), vec![0]);
    view.filter = Filter::Attention;
    assert_eq!(visible(&items, &view, &usage), vec![1]);
    view.filter = Filter::Category(Category::Password);
    assert_eq!(visible(&items, &view, &usage), vec![2]);
    let tally = counts(&items);
    assert_eq!((tally.all, tally.trash, tally.attention), (3, 1, 1));
    assert_eq!(tally.per[0], 2);
}

#[test]
fn recently_used_orders_by_the_usage_file_then_title() {
    let items = sample();
    let view = View {
        sort: Sort::Used,
        ..View::default()
    };
    let mut usage = HashMap::new();
    usage.insert("wifi".to_owned(), 50);
    usage.insert("router".to_owned(), 10);
    assert_eq!(visible(&items, &view, &usage), vec![2, 1, 0]);
}

#[test]
fn scrolling_only_moves_when_the_row_is_out_of_view() {
    assert_eq!(scroll_target(2, 0.0, 468.0), 0.0);
    assert_eq!(scroll_target(20, 0.0, 468.0), 20.0 * 48.0 + 48.0 - 468.0);
    assert_eq!(scroll_target(1, 480.0, 468.0), 48.0);
}
