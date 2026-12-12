//! Tests of the detail pane.

use super::*;
use sweeploom_vault::{Category, Health};

fn item_with(health: Health) -> ItemSummary {
    ItemSummary {
        name: "x".into(),
        title: "X".into(),
        category: Category::Login,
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
        health,
    }
}

#[test]
fn the_health_line_names_the_worst_problem_first() {
    let both = Health {
        weak: true,
        reused: 2,
        old: true,
    };
    assert_eq!(
        health_text(&item_with(both)).as_deref(),
        Some("Reused in 2 other items")
    );
    let one = Health {
        weak: false,
        reused: 1,
        old: false,
    };
    assert_eq!(
        health_text(&item_with(one)).as_deref(),
        Some("Reused in 1 other item")
    );
    assert_eq!(
        health_text(&item_with(Health {
            weak: true,
            ..Health::default()
        }))
        .as_deref(),
        Some("Weak password")
    );
    assert_eq!(health_text(&item_with(Health::default())), None);
}
