//! Shots of the move-to-bin confirmation. They need `SWEEPLOOM_SHOTS_FAKE=trash`
//! and an isolated app data dir plus home under the temp dir: the demo items are created inside the home
//! folder, which must be a throwaway one.

use eframe::egui;

use super::{ShotSpec, TourPicks, shot, sized};
use crate::app::SweepLoomApp;
use crate::nav::Nav;

/// Demo items: path under the home folder, and the size the dialog shows.
const FEW: [(&str, u64); 3] = [
    (".ollama/models", 1_620_000_000),
    ("Downloads/jdk-21_windows-x64_bin.zip", 188_000_000),
    (".cache/huggingface", 42_500_000),
];

fn many() -> Vec<(String, u64)> {
    let mut items: Vec<(String, u64)> = FEW.iter().map(|(p, s)| ((*p).to_owned(), *s)).collect();
    for index in 1..=12_u64 {
        items.push((
            format!("Projects/service-{index}/target"),
            index * 61_000_000,
        ));
    }
    items
}

/// Create the demo files in the isolated home and open the confirmation.
fn open(app: &mut SweepLoomApp, picks: &mut TourPicks, items: &[(String, u64)]) {
    app.nav = Nav::Cleanup;
    // Only inside a throwaway home under the temp dir: never write demo files into a real one.
    let isolated = std::env::var_os("SWEEPLOOM_APP_DATA").is_some()
        && app.locations.home.starts_with(std::env::temp_dir());
    if !picks.fake.trash || !isolated || crate::edition::STORE {
        picks.skip = true;
        return;
    }
    let home = app.locations.home.clone();
    let mut paths = Vec::new();
    for (relative, _) in items {
        let path = home.join(relative);
        if let Some(parent) = path.parent() {
            let _ = std::fs::create_dir_all(parent);
        }
        let made = if relative.contains('.') && !relative.starts_with('.') {
            std::fs::write(&path, b"demo")
        } else {
            std::fs::create_dir_all(&path).and_then(|()| std::fs::write(path.join("blob"), b"demo"))
        };
        if made.is_err() {
            picks.skip = true;
            return;
        }
        paths.push(path);
    }
    app.request_trash(&paths);
    let sizes: Vec<u64> = items.iter().map(|(_, size)| *size).collect();
    app.disk_actions.demo_sizes(&sizes);
}

fn few(app: &mut SweepLoomApp, _: &egui::Context, picks: &mut TourPicks) {
    let items: Vec<(String, u64)> = FEW.iter().map(|(p, s)| ((*p).to_owned(), *s)).collect();
    open(app, picks, &items);
}

fn long(app: &mut SweepLoomApp, _: &egui::Context, picks: &mut TourPicks) {
    open(app, picks, &many());
}

/// Shots of this package, in tour order.
pub(super) fn list() -> Vec<ShotSpec> {
    vec![
        shot("disk-confirm-trash", Nav::Cleanup, few, 2, false),
        shot("disk-confirm-trash-long", Nav::Cleanup, long, 2, false),
        sized(
            shot("disk-confirm-trash-880", Nav::Cleanup, long, 2, false),
            880.0,
            600.0,
        ),
    ]
}
