//! `sweeploom projects` — heat, git safety, cargo/node offers.

use std::path::Path;

use sweeploom_core::{Blocker, Warning};
use sweeploom_dev::{cargo_offers, classify_project, inspect, node_offers, python_offers};
use sweeploom_storage::{InventoryLimits, scan_inventory};

use crate::bytes::format_bytes;

/// `\tBLOCKED: why` or `\tWARNING: why`; nothing for a plain offer.
fn note(
    blocked: bool,
    blocker: Option<Blocker>,
    detail: Option<&str>,
    warning: Option<&Warning>,
) -> String {
    if blocked {
        let why = detail.or_else(|| blocker.map(Blocker::reason));
        return why.map_or_else(
            || "\tBLOCKED".to_owned(),
            |text| format!("\tBLOCKED: {text}"),
        );
    }
    warning.map_or_else(String::new, |item| format!("\tWARNING: {}", item.reason()))
}

pub fn run(root: &Path) {
    let report = match scan_inventory(root, InventoryLimits::default()) {
        Ok(report) => report,
        Err(error) => {
            eprintln!("scan failed: {error}");
            std::process::exit(1);
        }
    };
    let now = std::time::SystemTime::now();
    for project in &report.projects {
        let (source, artifact) = report.project_heat(project, now);
        println!(
            "{}\tkind={:?}\tsource={:?}\tartifact={:?}\tgit={}",
            project.display(),
            classify_project(project),
            source,
            artifact,
            inspect(project).label()
        );
        for offer in cargo_offers(project, &[]) {
            println!(
                "  cargo {:?}\t{}\trebuild={:?}{}",
                offer.mode,
                format_bytes(offer.logical_bytes),
                offer.rebuild,
                note(
                    offer.blocked,
                    offer.blocker,
                    offer.detail.as_deref(),
                    offer.warning.as_ref()
                )
            );
        }
        for offer in node_offers(project, &[]) {
            println!(
                "  {}\t{}\trebuild={:?}{}",
                offer.label,
                format_bytes(offer.logical_bytes),
                offer.rebuild,
                note(
                    offer.blocked,
                    offer.blocker,
                    offer.detail.as_deref(),
                    offer.warning.as_ref()
                )
            );
        }
        for offer in python_offers(project, &[]) {
            println!(
                "  python {}\t{}\trebuild={:?}{}",
                offer.label,
                format_bytes(offer.logical_bytes),
                offer.rebuild,
                note(
                    offer.blocked,
                    offer.blocker,
                    offer.detail.as_deref(),
                    offer.warning.as_ref()
                )
            );
        }
    }
}
