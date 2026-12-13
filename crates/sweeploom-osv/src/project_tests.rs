use super::*;

#[test]
fn collects_registry_packages_from_cargo_and_npm() {
    let mut packages = Vec::new();
    assert!(cargo(
        r#"
[[package]]
name = "workspace-member"
version = "0.1.0"
[[package]]
name = "serde"
version = "1.0.219"
source = "registry+https://github.com/rust-lang/crates.io-index"
[[package]]
name = "internal"
version = "1.0.0"
source = "registry+https://private.example/index"
"#,
        &mut packages
    ));
    assert!(npm::collect(
        r#"{"packages":{"":{"version":"0.0.1"},"node_modules/@scope/a":{"version":"1.2.3"},"node_modules/@scope/a/node_modules/b":{"version":"2.3.4"},"node_modules/local":{"version":"1.0.0","link":true}}}"#,
        &mut packages
    ));
    assert!(npm::collect(
        r#"{"dependencies":{"c":{"version":"1.0.0","dependencies":{"d":{"version":"2.0.0"}}}}}"#,
        &mut packages
    ));
    let names: Vec<_> = packages.iter().map(|pkg| pkg.name.as_str()).collect();
    assert_eq!(names, ["serde", "@scope/a", "b", "c", "d"]);
}

#[test]
fn collects_exact_python_requirements_and_composer_dev_packages() {
    let mut packages = Vec::new();
    assert!(!requirements(
        "Requests==2.30.0 # pinned\nfoo>=3\nbar==1.*",
        &mut packages
    ));
    assert!(composer(
        r#"{"packages":[],"packages-dev":[{"name":"vendor/tool","version":"v1.2.3"}]}"#,
        &mut packages
    ));
    assert_eq!(packages.len(), 2);
    assert_eq!(packages[0].name, "requests");
    assert_eq!(packages[1].version, "1.2.3");
}
