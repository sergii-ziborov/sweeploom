use super::*;
use crate::nav::Dest;

fn shape() -> MenuShape {
    MenuShape {
        live: true,
        vault: Some(true),
        hidden: false,
        fill: true,
        drives: vec![("d-1".into(), "Backup-64".into())],
        nav: nav_list(),
    }
}

fn ids(entries: &[Entry]) -> Vec<String> {
    let mut out = Vec::new();
    for entry in entries {
        match entry {
            Entry::Item { id, .. } => out.push(id.clone()),
            Entry::Sub { items, .. } => out.extend(ids(items)),
            _ => {}
        }
    }
    out
}

/// The plan turns into a real native menu (a Windows menu handle; nothing is shown).
#[cfg(windows)]
#[test]
fn the_plan_builds_a_native_menu() {
    let mut many = shape();
    many.drives.push(("d-2".into(), "KEY".into()));
    for state in [Some(true), Some(false), None] {
        many.vault = state;
        assert!(build(&plan(&many)).is_some());
    }
}

#[test]
fn every_menu_id_maps_to_a_command_and_the_stale_ones_do_not() {
    let mut all = shape();
    all.drives.push(("d-2".into(), "KEY".into()));
    for state in [Some(true), Some(false), None] {
        for hidden in [false, true] {
            let mut variant = all.clone();
            variant.vault = state;
            variant.hidden = hidden;
            for id in ids(&plan(&variant)) {
                assert!(command_from_id(&id).is_some(), "{id}");
            }
        }
    }
    for stale in [
        "explorer", "review", "projects", "rebuild", "overview", "go:", "sync:",
    ] {
        assert_eq!(command_from_id(stale), None, "{stale}");
    }
    assert_eq!(command_from_id("header"), None);
    assert_eq!(command_from_id("quit"), Some(TrayCommand::Quit));
    assert_eq!(
        command_from_id("go:watch"),
        Some(TrayCommand::Open(Dest::Screen(Nav::Watch)))
    );
    assert_eq!(
        command_from_id("sync:d-2"),
        Some(TrayCommand::SyncDrive("d-2".into()))
    );
}

#[test]
fn the_go_to_submenu_is_the_visible_nav_list() {
    let plan = plan(&shape());
    let Some(Entry::Sub { items, .. }) = plan
        .iter()
        .find(|entry| matches!(entry, Entry::Sub { label, .. } if label == "Go to"))
    else {
        panic!("no Go to submenu");
    };
    let labels: Vec<_> = items
        .iter()
        .map(|entry| match entry {
            Entry::Item { label, .. } => label.clone(),
            _ => String::new(),
        })
        .collect();
    let want: Vec<_> = nav_list()
        .iter()
        .map(|nav| nav.label().to_owned())
        .collect();
    assert_eq!(labels, want);
}

#[test]
fn labels_follow_the_window_and_the_vault() {
    let mut shown = shape();
    assert!(ids(&plan(&shown)).contains(&"hide".to_owned()));
    shown.hidden = true;
    assert!(ids(&plan(&shown)).contains(&"show".to_owned()));
    assert!(ids(&plan(&shown)).contains(&"lock".to_owned()));
    shown.vault = Some(false);
    assert!(ids(&plan(&shown)).contains(&"unlock".to_owned()));
    let Entry::Header(text) = &plan(&shown)[0] else {
        panic!("no header");
    };
    assert_eq!(text, "SweepLoom — Live · Vault locked");
    shown.vault = None;
    assert!(matches!(&plan(&shown)[0], Entry::Header(text) if text.ends_with("No vault")));
}

#[test]
fn sync_is_one_item_for_one_drive_a_submenu_for_more_and_absent_for_none() {
    let mut one = shape();
    assert!(ids(&plan(&one)).contains(&"sync:all".to_owned()));
    assert!(!ids(&plan(&one)).iter().any(|id| id == "sync:d-1"));
    one.drives.push(("d-2".into(), "KEY".into()));
    let many = ids(&plan(&one));
    assert!(many.contains(&"sync:d-1".to_owned()) && many.contains(&"sync:d-2".to_owned()));
    one.drives.clear();
    assert!(!ids(&plan(&one)).iter().any(|id| id.starts_with("sync:")));
    one.fill = false;
    assert!(!ids(&plan(&one)).contains(&"fill".to_owned()));
}
