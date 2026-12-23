//! Fake Explorer scans of C: and D:, shaped like the real `InventoryReport`.
//!
//! C: sums to 600 GiB scanned plus 12 GiB the scan could not see (612 GiB used).
//! D: sums to 840 GiB. Paths use Windows separators on every OS, so tests are the same everywhere.

use std::path::PathBuf;

use sweeploom_storage::{DirectoryNode, InventoryReport, PathCategory, classify_path_component};

use crate::fake_data::GIB;

/// A folder (with children) or a file, sized in GiB.
enum N {
    Dir(&'static str, f64, Vec<N>),
    File(&'static str, f64),
}

fn dir(name: &'static str, gib: f64, kids: Vec<N>) -> N {
    N::Dir(name, gib, kids)
}

fn leaf(name: &'static str, gib: f64) -> N {
    N::Dir(name, gib, Vec::new())
}

fn join(parent: &str, name: &str) -> String {
    if parent.ends_with('\\') {
        format!("{parent}{name}")
    } else {
        format!("{parent}\\{name}")
    }
}

fn build(parent: &str, node: &N) -> DirectoryNode {
    let (name, gib, kids, is_file) = match node {
        N::Dir(name, gib, kids) => (*name, *gib, kids.as_slice(), false),
        N::File(name, gib) => (*name, *gib, [].as_slice(), true),
    };
    let path = join(parent, name);
    let bytes = (gib * GIB as f64) as u64;
    DirectoryNode {
        children: kids.iter().map(|kid| build(&path, kid)).collect(),
        category: if parent.is_empty() {
            PathCategory::Unknown
        } else {
            classify_path_component(name)
        },
        path: PathBuf::from(path),
        logical_bytes: bytes,
        allocated_bytes: Some(bytes),
        files: if is_file { 1 } else { bytes / (3 << 20) },
        directories: kids.len() as u64,
        newest_mtime: None,
        newest_source_mtime: None,
        newest_generated_mtime: None,
        is_file,
        incomplete: false,
    }
}

fn root_node(root: &'static str, gib: f64, kids: &[N]) -> DirectoryNode {
    let mut node = build("", &dir(root, gib, Vec::new()));
    node.path = PathBuf::from(root);
    let prefix = root.trim_end_matches('\\');
    node.children = kids.iter().map(|kid| build(prefix, kid)).collect();
    node.directories = kids.len() as u64;
    node
}

fn c_tree() -> Vec<N> {
    let local = dir(
        "Local",
        70.0,
        vec![
            leaf("Temp", 9.0),
            leaf("npm-cache", 6.1),
            leaf("Docker", 24.0),
            leaf("Programs", 12.0),
            leaf("Packages", 10.0),
        ],
    );
    let src = dir(
        "src",
        30.0,
        vec![
            dir(
                "sweeploom",
                16.0,
                vec![leaf("target", 11.0), leaf(".git", 2.0), leaf("crates", 1.0)],
            ),
            dir(
                "webapp",
                14.0,
                vec![leaf("node_modules", 9.0), leaf("dist", 1.5)],
            ),
        ],
    );
    let me = dir(
        "me",
        374.0,
        vec![
            leaf("Pictures", 120.0),
            dir("AppData", 88.0, vec![local, leaf("Roaming", 18.0)]),
            dir("Documents", 74.0, vec![src, leaf("Reports", 44.0)]),
            leaf("Downloads", 52.0),
            leaf("Videos", 40.0),
        ],
    );
    vec![
        dir("Users", 380.0, vec![me, leaf("Public", 6.0)]),
        dir(
            "Program Files",
            98.0,
            vec![
                leaf("Docker", 14.0),
                leaf("Adobe", 31.0),
                leaf("Microsoft Office", 18.0),
            ],
        ),
        dir(
            "Windows",
            61.0,
            vec![
                leaf("WinSxS", 14.0),
                leaf("System32", 22.0),
                leaf("Installer", 9.0),
                leaf("SoftwareDistribution", 6.0),
            ],
        ),
        leaf("Windows.old", 22.0),
        leaf("$Recycle.Bin", 4.4),
        N::File("pagefile.sys", 16.0),
        N::File("hiberfil.sys", 12.8),
        leaf("ProgramData", 5.8),
    ]
}

fn d_tree() -> Vec<N> {
    vec![
        dir(
            "Projects",
            210.0,
            vec![
                dir(
                    "sweeploom",
                    62.0,
                    vec![leaf("target", 38.0), leaf(".git", 6.0), leaf("docs", 1.0)],
                ),
                dir(
                    "webapp",
                    38.0,
                    vec![leaf("node_modules", 14.0), leaf("dist", 3.0)],
                ),
                leaf("archive", 70.0),
            ],
        ),
        leaf("Video", 260.0),
        leaf("Photos", 180.0),
        leaf("Backups", 150.0),
        leaf("Downloads", 40.0),
    ]
}

/// The fake scan of a volume root, by drive letter. `None` for other letters.
#[must_use]
pub fn report(letter: char) -> Option<InventoryReport> {
    let (root, gib, kids, projects): (&'static str, f64, Vec<N>, &[&str]) = match letter {
        'C' => (
            "C:\\",
            600.0,
            c_tree(),
            &["C:\\Users\\me\\Documents\\src\\sweeploom"],
        ),
        'D' => (
            "D:\\",
            840.0,
            d_tree(),
            &["D:\\Projects\\sweeploom", "D:\\Projects\\webapp"],
        ),
        _ => return None,
    };
    let bytes = (gib * GIB as f64) as u64;
    Some(InventoryReport {
        root: PathBuf::from(root),
        tree: root_node(root, gib, &kids),
        projects: projects.iter().map(PathBuf::from).collect(),
        project_bytes: projects
            .iter()
            .map(|p| (PathBuf::from(p), bytes / 40))
            .collect(),
        project_disk_bytes: projects
            .iter()
            .map(|p| (PathBuf::from(p), bytes / 40))
            .collect(),
        entries: bytes / (3 << 20),
        errors: 0,
        capped: false,
        project_facts: Vec::new(),
        projects_truncated: false,
        walked: Vec::new(),
        git_roots: Vec::new(),
        unread: Vec::new(),
    })
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn c_sums_to_600_gib_and_d_to_840() {
        let c = report('C').unwrap();
        let top: u64 = c.tree.children.iter().map(|n| n.logical_bytes).sum();
        let want = 600 * GIB;
        assert!(top.abs_diff(want) < GIB / 10, "{top} vs {want}");
        assert_eq!(c.tree.logical_bytes, want);
        let d = report('D').unwrap();
        let top: u64 = d.tree.children.iter().map(|n| n.logical_bytes).sum();
        assert_eq!(top, 840 * GIB);
        assert!(report('Z').is_none());
    }

    #[test]
    fn children_never_outweigh_their_parent() {
        fn check(node: &DirectoryNode) {
            let kids: u64 = node.children.iter().map(|n| n.logical_bytes).sum();
            assert!(
                kids <= node.logical_bytes + GIB / 100,
                "{}",
                node.path.display()
            );
            node.children.iter().for_each(check);
        }
        check(&report('C').unwrap().tree);
        check(&report('D').unwrap().tree);
    }

    #[test]
    fn paths_use_windows_separators_and_files_are_marked() {
        let c = report('C').unwrap();
        let users = c
            .tree
            .children
            .iter()
            .find(|n| n.path.to_str() == Some("C:\\Users"))
            .unwrap();
        assert_eq!(users.children[0].path.to_str(), Some("C:\\Users\\me"));
        let page = c.tree.children.iter().find(|n| n.is_file).unwrap();
        assert_eq!(page.path.to_str(), Some("C:\\pagefile.sys"));
        let d = report('D').unwrap();
        let target = &d.tree.children[0].children[0].children[0];
        assert_eq!(
            target.path.to_str(),
            Some("D:\\Projects\\sweeploom\\target")
        );
        assert_eq!(target.category, PathCategory::Generated);
    }
}
