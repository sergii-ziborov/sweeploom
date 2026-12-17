//! Project facts ride beside the scan history, never inside it.

use super::*;

#[test]
fn project_facts_wait_for_the_registry_and_never_reach_the_archive() {
    let root = std::env::temp_dir().join(format!(
        "sweeploom-history-facts-{}-{}",
        std::process::id(),
        now_ms()
    ));
    let project = root.join("project");
    fs::create_dir_all(&project).unwrap();
    fs::write(project.join("Cargo.toml"), b"[package]").unwrap();
    fs::write(project.join("Cargo.lock"), b"version = 4").unwrap();
    let path = root.join("data/history.json");
    let mut history = ScanHistory::load(path.clone());
    let mut report =
        sweeploom_storage::scan_inventory(&project, sweeploom_storage::InventoryLimits::gui())
            .unwrap();
    assert_eq!(report.project_facts.len(), 1);
    let facts = report.take_project_scan();
    history.queue_explorer(prepare_explorer(&report, 1000));
    assert!(!history.drain_explorer(usize::MAX));
    history.queue_projects(facts.clone());
    history.flush();
    let text = fs::read_to_string(&path).unwrap();
    for key in [
        "project_facts",
        "projects_truncated",
        "walked",
        "Cargo.lock",
    ] {
        assert!(!text.contains(key), "{key} was archived");
    }
    assert_eq!(history.take_projects(), Some(facts));
    assert_eq!(history.take_projects(), None);
    fs::remove_dir_all(root).ok();
}
