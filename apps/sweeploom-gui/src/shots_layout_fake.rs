//! Synthetic data for the layout shots: an unlocked vault and saved disk scans.

use std::path::PathBuf;

use eframe::egui;
use sweeploom_storage::{DirectoryNode, DiskUsage, InventoryReport, PathCategory};

use crate::app::SweepLoomApp;
use crate::scan_history::{Basis, SavedScan, Source, now_ms};

/// Show the Vault unlocked on its Logins part, with rows of every kind.
pub(super) fn unlocked_vault(app: &mut SweepLoomApp, ctx: &egui::Context) {
    // Read the saved session first, so the frame does not overwrite the fake.
    app.vault.load_saved();
    app.vault.unlocked = true;
    app.vault.folder = "C:\\Users\\demo\\Vault".to_owned();
    app.vault.items = ["github", "npm", "crates-io", "docker-hub", "openai"]
        .iter()
        .map(|name| format!("{name}-token  token"))
        .collect();
    app.vault.pins = [
        "notes  C:\\work\\notes  .",
        "dotfiles  C:\\work\\dots  .gitconfig",
    ]
    .map(str::to_owned)
    .to_vec();
    app.vault.logins.views = (1..=14)
        .map(|n| sweeploom_vault::LoginView {
            name: format!("service-{n}"),
            username: format!("demo{n}@example.com"),
            targets: vec![format!("site:service{n}.example.com")],
            sequence: None,
        })
        .collect();
    ctx.data_mut(|data| data.insert_temp(egui::Id::new("vault-list"), 1_usize));
}

fn report(root: &str, bytes: u64) -> InventoryReport {
    let path = PathBuf::from(root);
    InventoryReport {
        root: path.clone(),
        tree: DirectoryNode {
            path,
            logical_bytes: bytes,
            allocated_bytes: Some(bytes),
            files: bytes / 40_000,
            directories: 120,
            newest_mtime: None,
            newest_source_mtime: None,
            newest_generated_mtime: None,
            category: PathCategory::Unknown,
            children: Vec::new(),
            is_file: false,
            incomplete: false,
        },
        projects: Vec::new(),
        project_bytes: Vec::new(),
        project_disk_bytes: Vec::new(),
        entries: bytes / 30_000,
        errors: 0,
        capped: false,
    }
}

/// Two saved Explorer scans and a handful of measurements with a history.
pub(super) fn disk_scans(app: &mut SweepLoomApp) {
    if !app.scan_history.scans().is_empty() {
        return;
    }
    let day = 86_400_000_u64;
    let now = now_ms();
    for (age, root, gib) in [(6, "C:\\Users\\demo", 212_u64), (1, "C:\\Work", 86)] {
        let at = now - age * day;
        app.scan_history.push_scan(SavedScan {
            at,
            report: report(root, gib << 30),
        });
    }
    let places = [
        ("C:\\Users\\demo\\.cargo", 18_u64),
        ("C:\\Work\\sweeploom\\target", 41),
        ("C:\\Work\\site\\node_modules", 9),
        ("C:\\Users\\demo\\AppData\\Local\\Temp", 6),
        ("C:\\Users\\demo\\Downloads", 24),
    ];
    for step in 0..4_u64 {
        let values = places
            .iter()
            .map(|(path, gib)| {
                let bytes = (gib + step * (gib % 5 + 1)) << 30;
                let usage = DiskUsage {
                    bytes,
                    logical_bytes: bytes,
                    files: bytes / 50_000,
                    errors: 0,
                    complete: true,
                };
                (PathBuf::from(path), usage, Basis::Allocated)
            })
            .collect();
        app.scan_history
            .record_batch(Source::Explorer, values, now - (3 - step) * day);
    }
    app.disk_history_selected = Some((
        Source::Explorer,
        PathBuf::from("C:\\Work\\sweeploom\\target"),
    ));
}
