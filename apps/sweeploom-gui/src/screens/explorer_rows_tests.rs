use super::*;

fn node(name: &str, bytes: u64, children: Vec<DirectoryNode>) -> DirectoryNode {
    DirectoryNode {
        path: PathBuf::from(name),
        logical_bytes: bytes,
        allocated_bytes: None,
        files: 1,
        directories: children.len() as u64,
        newest_mtime: None,
        newest_source_mtime: None,
        newest_generated_mtime: None,
        category: PathCategory::Unknown,
        children,
        is_file: false,
        incomplete: false,
    }
}

fn names(lines: &[Line]) -> Vec<&str> {
    lines.iter().map(|line| line.name.as_str()).collect()
}

#[test]
fn closed_folders_hide_nested_children() {
    let tree = node(
        "root",
        9,
        vec![node(
            "cache",
            8,
            vec![node("huggingface", 7, vec![node("hub", 6, vec![])])],
        )],
    );
    let closed = visible_lines(&tree, Sort::size_desc(), &HashSet::new());
    assert_eq!(names(&closed), ["cache"]);
    let mut open = HashSet::new();
    open.insert(path_key(std::path::Path::new("cache")));
    let nested = visible_lines(&tree, Sort::size_desc(), &open);
    assert_eq!(names(&nested), ["cache", "huggingface"]);
}
#[test]
fn explorer_sorts_disk_size_files_and_names_in_both_directions() {
    let mut a = node("Alpha", 10000, vec![]);
    a.allocated_bytes = Some(10);
    a.files = 100;
    let mut z = node("Zulu", 100, vec![]);
    z.allocated_bytes = Some(100);
    z.files = 2;
    let root = node("root", 10100, vec![a, z]);
    assert_eq!(
        names(&visible_lines(&root, Sort::size_desc(), &HashSet::new())),
        ["Zulu", "Alpha"]
    );
    assert_eq!(
        names(&visible_lines(
            &root,
            Sort {
                col: Col::Procs,
                desc: true
            },
            &HashSet::new()
        )),
        ["Alpha", "Zulu"]
    );
    assert_eq!(
        names(&visible_lines(
            &root,
            Sort {
                col: Col::Name,
                desc: true
            },
            &HashSet::new()
        )),
        ["Zulu", "Alpha"]
    );
}

#[test]
fn simulator_udid_row_uses_the_device_plist_name() {
    let root = std::env::temp_dir().join(format!("sweeploom-explorer-sim-{}", std::process::id()));
    let dir = root
        .join("CoreSimulator")
        .join("Devices")
        .join("F5EDECC1-9AA3-40BC-9A04-04F8D637236C");
    std::fs::create_dir_all(&dir).unwrap();
    std::fs::write(
        dir.join("device.plist"),
        "<dict><key>name</key><string>Shots Duo</string><key>runtime</key><string>com.apple.CoreSimulator.SimRuntime.iOS-27-1</string></dict>",
    )
    .unwrap();
    let mut device = node("ignored", 10, vec![]);
    device.path = dir;
    let mut devices = node("Devices", 10, vec![device]);
    devices.path = root.join("CoreSimulator").join("Devices");
    let lines = visible_lines(&devices, Sort::size_desc(), &HashSet::new());
    assert_eq!(names(&lines), ["Shots Duo · iOS 27.1"]);
    assert!(
        lines[0]
            .path
            .ends_with("F5EDECC1-9AA3-40BC-9A04-04F8D637236C")
    );
    let _ = std::fs::remove_dir_all(&root);
}
