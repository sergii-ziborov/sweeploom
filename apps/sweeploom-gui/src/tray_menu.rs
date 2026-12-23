//! The classic native tray menu (D.4): Windows "Classic" style and macOS.
//!
//! The menu is described as plain `Entry` values by `plan`, so its content and ids are tested
//! without a menu toolkit. `build` turns a plan into a `muda` menu. The menu is rebuilt when its
//! `MenuShape` changes (window shown or hidden, vault state, connected drives), at most once a
//! second while hidden and on every tray command.

use super::TrayCommand;
use crate::nav::Nav;
use crate::tray_panel::{dest_of, nav_list};

/// Everything that decides what the menu looks like.
#[derive(Clone, Debug, Default, PartialEq, Eq)]
#[cfg_attr(not(any(windows, target_os = "macos")), allow(dead_code))]
pub(crate) struct MenuShape {
    /// Watch is running.
    pub live: bool,
    /// `Some(true)` unlocked, `Some(false)` locked, `None` no vault yet.
    pub vault: Option<bool>,
    /// The main window is hidden in the tray.
    pub hidden: bool,
    /// Offer Quick Fill (full edition).
    pub fill: bool,
    /// Connected drives as (id, name). Empty in the App Store edition.
    pub drives: Vec<(String, String)>,
    /// The Go-to entries.
    pub nav: Vec<Nav>,
}

/// One line of the menu.
#[cfg(any(windows, target_os = "macos", test))]
#[derive(Clone, Debug, PartialEq, Eq)]
pub(crate) enum Entry {
    /// A disabled status line.
    Header(String),
    /// A clickable item.
    Item {
        /// Menu id, see `command_from_id`.
        id: String,
        /// Text.
        label: String,
    },
    /// A separator.
    Sep,
    /// A submenu.
    Sub {
        /// Text.
        label: String,
        /// Its items.
        items: Vec<Entry>,
    },
}

#[cfg(any(windows, target_os = "macos", test))]
fn item(id: &str, label: &str) -> Entry {
    Entry::Item {
        id: id.to_owned(),
        label: label.to_owned(),
    }
}

#[cfg(any(windows, target_os = "macos", test))]
fn header(shape: &MenuShape) -> String {
    let watch = if shape.live { "Live" } else { "Idle" };
    let vault = match shape.vault {
        Some(true) => "Vault unlocked",
        Some(false) => "Vault locked",
        None => "No vault",
    };
    format!("SweepLoom — {watch} · {vault}")
}

#[cfg(any(windows, target_os = "macos", test))]
fn sync_entries(shape: &MenuShape) -> Vec<Entry> {
    match shape.drives.as_slice() {
        [] => Vec::new(),
        [_] => vec![item("sync:all", "Sync now")],
        many => {
            let mut items = vec![item("sync:all", "All drives")];
            items.extend(
                many.iter()
                    .map(|(id, name)| item(&format!("sync:{id}"), name)),
            );
            vec![Entry::Sub {
                label: "Sync now".to_owned(),
                items,
            }]
        }
    }
}

/// The menu for `shape`, in order.
#[cfg(any(windows, target_os = "macos", test))]
pub(crate) fn plan(shape: &MenuShape) -> Vec<Entry> {
    let mut out = vec![Entry::Header(header(shape)), Entry::Sep];
    out.push(if shape.hidden {
        item("show", "Open SweepLoom")
    } else {
        item("hide", "Hide SweepLoom")
    });
    if shape.fill {
        out.push(item("fill", "Quick Fill…"));
    }
    out.push(match shape.vault {
        Some(true) => item("lock", "Lock vault"),
        Some(false) => item("unlock", "Unlock vault…"),
        None => item("unlock", "Set up vault…"),
    });
    out.extend(sync_entries(shape));
    out.push(Entry::Sep);
    out.push(Entry::Sub {
        label: "Go to".to_owned(),
        items: shape
            .nav
            .iter()
            .map(|nav| item(&format!("go:{}", nav.label().to_lowercase()), nav.label()))
            .collect(),
    });
    out.push(Entry::Sep);
    out.push(item("quit", "Quit SweepLoom"));
    out
}

/// The command a menu id stands for. Ids of items the menu no longer has (`explorer`, `review`,
/// `projects`, `rebuild`) and screens hidden in this edition give `None`.
#[must_use]
#[cfg_attr(not(any(windows, target_os = "macos")), allow(dead_code))]
pub(crate) fn command_from_id(id: &str) -> Option<TrayCommand> {
    Some(match id {
        "show" => TrayCommand::Show,
        "hide" => TrayCommand::Hide,
        "lock" => TrayCommand::Lock,
        "unlock" => TrayCommand::Unlock,
        "fill" => TrayCommand::QuickFill,
        "sync:all" => TrayCommand::SyncAll,
        "quit" => TrayCommand::Quit,
        other => {
            if let Some(name) = other.strip_prefix("go:") {
                let nav = nav_list()
                    .into_iter()
                    .find(|nav| nav.label().to_lowercase() == name)?;
                return Some(TrayCommand::Open(dest_of(nav)));
            }
            let drive = other
                .strip_prefix("sync:")
                .filter(|rest| !rest.is_empty())?;
            return Some(TrayCommand::SyncDrive(drive.to_owned()));
        }
    })
}

#[cfg(any(windows, target_os = "macos"))]
pub(crate) use native::{Built, build};

#[cfg(any(windows, target_os = "macos"))]
mod native {
    use tray_icon::menu::{IsMenuItem, Menu, MenuItem, PredefinedMenuItem, Submenu};

    use super::Entry;

    /// A built menu and the items that must stay alive with it.
    pub(crate) struct Built {
        menu: Menu,
        _items: Vec<MenuItem>,
        _subs: Vec<Submenu>,
        _seps: Vec<PredefinedMenuItem>,
    }

    impl Built {
        /// The menu to attach to the tray icon.
        pub(crate) fn menu(&self) -> Menu {
            self.menu.clone()
        }
    }

    trait Parent {
        fn add(&self, item: &dyn IsMenuItem) -> Option<()>;
    }

    impl Parent for Menu {
        fn add(&self, item: &dyn IsMenuItem) -> Option<()> {
            self.append(item).ok()
        }
    }

    impl Parent for Submenu {
        fn add(&self, item: &dyn IsMenuItem) -> Option<()> {
            self.append(item).ok()
        }
    }

    #[derive(Default)]
    struct Keep {
        items: Vec<MenuItem>,
        subs: Vec<Submenu>,
        seps: Vec<PredefinedMenuItem>,
    }

    fn fill(parent: &dyn Parent, entries: &[Entry], keep: &mut Keep) -> Option<()> {
        for entry in entries {
            match entry {
                Entry::Header(text) => {
                    let line = MenuItem::with_id("header", text, false, None);
                    parent.add(&line)?;
                    keep.items.push(line);
                }
                Entry::Item { id, label } => {
                    let line = MenuItem::with_id(id.as_str(), label, true, None);
                    parent.add(&line)?;
                    keep.items.push(line);
                }
                Entry::Sep => {
                    let sep = PredefinedMenuItem::separator();
                    parent.add(&sep)?;
                    keep.seps.push(sep);
                }
                Entry::Sub { label, items } => {
                    let sub = Submenu::new(label, true);
                    fill(&sub, items, keep)?;
                    parent.add(&sub)?;
                    keep.subs.push(sub);
                }
            }
        }
        Some(())
    }

    /// Build the native menu. `None` when the OS refuses an item.
    pub(crate) fn build(entries: &[Entry]) -> Option<Built> {
        let menu = Menu::new();
        let mut keep = Keep::default();
        fill(&menu, entries, &mut keep)?;
        Some(Built {
            menu,
            _items: keep.items,
            _subs: keep.subs,
            _seps: keep.seps,
        })
    }
}

#[cfg(test)]
#[path = "tray_menu_tests.rs"]
mod tests;
