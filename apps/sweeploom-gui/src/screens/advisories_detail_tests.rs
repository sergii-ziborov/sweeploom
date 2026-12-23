use std::path::PathBuf;

use eframe::egui;
use sweeploom_osv::{Hit, Kind};

use super::*;

fn hit() -> Hit {
    Hit {
        package: "left-pad".to_owned(),
        version: "1.0.0".to_owned(),
        ecosystem: "npm".to_owned(),
        source: "package-lock.json".to_owned(),
        id: "GHSA-1".to_owned(),
        summary: "A vulnerability".to_owned(),
        description: "First line\nSecond line".to_owned(),
        references: vec!["https://example.com/advisory".to_owned()],
        severity: "HIGH".to_owned(),
        cvss: Some("CVSS:3.1/AV:N/AC:L/PR:N/UI:N/S:U/C:H/I:H/A:H".to_owned()),
        aliases: vec!["CVE-2026-0001".to_owned()],
        published: "2026-01-01T00:00:00Z".to_owned(),
        modified: "2026-01-02T00:00:00Z".to_owned(),
        kind: Kind::Vulnerability,
        fixed: vec!["1.0.1".to_owned()],
        detailed: true,
        used_in: vec![PathBuf::from("/work/repoA"), PathBuf::from("/work/repoB")],
    }
}

#[test]
fn unavailable_details_and_no_fix_are_distinct() {
    let mut item = hit();
    item.detailed = false;
    item.fixed.clear();
    assert_eq!(fix_label(&item), "Details unavailable");
    item.detailed = true;
    assert_eq!(fix_label(&item), "No fix listed");
    item.fixed.push("1.0.1".to_owned());
    assert_eq!(fix_label(&item), "Fixed in 1.0.1");
}

#[test]
fn detail_text_contains_context_folders_dates_links_and_description() {
    let text = detail_text(&hit());
    for expected in [
        "GHSA-1",
        "First line\nSecond line",
        "left-pad",
        "CVE-2026-0001",
        "2026-01-01",
        "2026-01-02",
        "repoA",
        "repoB",
        "https://example.com/advisory",
        "https://osv.dev/vulnerability/GHSA-1",
        "9.8",
    ] {
        assert!(text.contains(expected), "missing {expected:?}:\n{text}");
    }
}

#[test]
fn repeated_summary_and_consecutive_description_blocks_appear_once() {
    let mut item = hit();
    item.description =
        "A vulnerability\n\nA vulnerability\n\nExploit details.\n\nExploit details.".to_owned();
    let text = detail_text(&item);
    assert_eq!(text.matches("A vulnerability").count(), 1, "{text}");
    assert_eq!(text.matches("Exploit details.").count(), 1, "{text}");
}

#[test]
fn unmaintained_notices_are_not_called_vulnerabilities() {
    let mut item = hit();
    item.kind = Kind::Unmaintained;
    let text = detail_text(&item);
    assert!(text.contains("Unmaintained notice"));
    assert!(!text.contains("Kind: Vulnerability"));
}

#[test]
fn modal_content_reserves_padding_inside_its_frame() {
    assert_eq!(
        detail_content_size(egui::vec2(760.0, 620.0)),
        egui::vec2(760.0 - 2.0 * theme::LG, 620.0 - 2.0 * theme::LG)
    );
}

#[test]
fn modal_size_stays_inside_short_and_large_windows() {
    for size in [egui::vec2(400.0, 300.0), egui::vec2(880.0, 600.0)] {
        let actual = detail_size(size);
        assert!(actual.x <= size.x - 16.0);
        assert!(actual.y <= size.y - 16.0);
        assert!(actual.x >= 160.0 && actual.y >= 120.0);
    }
}
