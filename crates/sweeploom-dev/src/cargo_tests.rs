use super::*;

#[test]
fn missing_cargo_toml_yields_nothing() {
    assert!(cargo_offers(Path::new("/no-such-sweeploom-cargo"), &[]).is_empty());
}

#[test]
fn discovers_debug_and_full_target() {
    use std::fs;
    let root = std::env::temp_dir().join(format!("sweeploom-cargo-{}", std::process::id()));
    let _ = fs::remove_dir_all(&root);
    fs::create_dir_all(root.join("target").join("debug")).unwrap();
    fs::write(root.join("Cargo.toml"), "[package]\nname=\"demo\"\n").unwrap();
    fs::write(
        root.join("target").join("debug").join("a.rlib"),
        vec![0_u8; 2048],
    )
    .unwrap();
    let offers = cargo_offers(&root, &[]);
    assert!(offers.iter().any(|item| item.mode == CargoTrim::Balanced));
    assert!(offers.iter().any(|item| item.mode == CargoTrim::Full));
    assert!(offers.iter().all(|item| item.logical_bytes >= 2048));
    let _ = fs::remove_dir_all(&root);
}

#[test]
fn workspace_member_offers_belong_to_the_root_target() {
    use std::fs;
    let root = std::env::temp_dir().join(format!(
        "sweeploom-cargo-ws-{}-{}",
        std::process::id(),
        std::time::SystemTime::now()
            .duration_since(std::time::UNIX_EPOCH)
            .map(|item| item.as_nanos())
            .unwrap_or(0)
    ));
    let member = root.join("crates").join("api");
    fs::create_dir_all(member.join("src")).unwrap();
    fs::create_dir_all(root.join("target").join("debug")).unwrap();
    fs::write(
        root.join("Cargo.toml"),
        "[workspace]\nmembers = [\"crates/*\"]\n",
    )
    .unwrap();
    fs::write(member.join("Cargo.toml"), "[package]\nname = \"api\"\n").unwrap();
    fs::write(
        root.join("target").join("debug").join("a.rlib"),
        vec![0_u8; 2048],
    )
    .unwrap();
    let offers = cargo_offers(&member, &[]);
    assert_eq!(offers[0].project, root);
    assert!(offers.iter().any(|item| item.mode == CargoTrim::Full));
    assert!(offers.iter().all(|item| item.logical_bytes >= 2048));
    let _ = fs::remove_dir_all(&root);
}

#[test]
fn standard_incremental_is_light() {
    use std::fs;
    let root = std::env::temp_dir().join(format!("sweeploom-cargo-inc-{}", std::process::id()));
    let _ = fs::remove_dir_all(&root);
    fs::create_dir_all(root.join("target").join("debug").join("incremental")).unwrap();
    fs::write(root.join("Cargo.toml"), "[package]\nname=\"demo\"\n").unwrap();
    fs::write(
        root.join("target")
            .join("debug")
            .join("incremental")
            .join("a"),
        vec![0_u8; 1024],
    )
    .unwrap();
    let offers = cargo_offers(&root, &[]);
    let light = offers
        .iter()
        .find(|item| item.mode == CargoTrim::Light)
        .expect("light");
    assert!(light.path.ends_with("incremental"));
    assert!(light.path.to_string_lossy().contains("debug"));
    let _ = fs::remove_dir_all(&root);
}

#[test]
fn src_target_dir_is_not_offered() {
    use std::fs;
    let root = std::env::temp_dir().join(format!("sweeploom-cargo-src-{}", std::process::id()));
    let _ = fs::remove_dir_all(&root);
    fs::create_dir_all(root.join("src")).unwrap();
    fs::create_dir_all(root.join(".cargo")).unwrap();
    fs::write(root.join("Cargo.toml"), "[package]\nname=\"demo\"\n").unwrap();
    fs::write(root.join("src").join("lib.rs"), "pub fn x() {}\n").unwrap();
    fs::write(
        root.join(".cargo").join("config.toml"),
        "[build]\ntarget-dir = \"src\"\n",
    )
    .unwrap();
    let offers = cargo_offers(&root, &[]);
    assert!(
        offers
            .iter()
            .all(|item| !item.path.ends_with("src") && !item.path.join("lib.rs").exists()),
        "{offers:?}"
    );
    let _ = fs::remove_dir_all(&root);
}
