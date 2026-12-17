//! Python lockfiles: poetry.lock, uv.lock, pdm.lock, Pipfile.lock. One fixture
//! per format.

use super::tests::{pairs, read, run};
use super::*;
use crate::test_dirs::Scratch;

const POETRY: &str = include_str!("fixtures/poetry.toml");
const UV: &str = include_str!("fixtures/uv.toml");
const PDM: &str = include_str!("fixtures/pdm.toml");
const PIPFILE: &str = include_str!("fixtures/pipfile.json");

#[test]
fn poetry_sends_pypi_packages_and_skips_other_sources() {
    let (packages, notes, complete) = run(py::poetry, POETRY);
    assert!(complete);
    assert_eq!(
        pairs(&packages),
        [
            "explicit-pypi 0.9.0",
            "requests 2.31.0",
            "zope-interface 6.1"
        ]
    );
    // Another index, a git repository, and a folder.
    assert_eq!(
        notes,
        ["poetry.lock packages from another index, a git repository, or a path were not sent: 3."]
    );
}

#[test]
fn uv_sends_registry_packages_from_pypi_only() {
    let (packages, notes, complete) = run(py::uv, UV);
    assert!(complete);
    assert_eq!(pairs(&packages), ["requests 2.31.0", "urllib3 2.2.1"]);
    // The project itself and the editable install are not notes.
    assert_eq!(
        notes,
        ["uv.lock packages from another index, a git repository, or a path were not sent: 3."]
    );
}

#[test]
fn pdm_skips_git_and_url_packages_and_the_project_itself() {
    let (packages, notes, complete) = run(py::pdm, PDM);
    assert!(complete);
    assert_eq!(
        pairs(&packages),
        ["requests 2.31.0", "typing-extensions 4.9.0"]
    );
    assert_eq!(
        notes,
        ["pdm.lock packages from another index, a git repository, or a path were not sent: 2."]
    );
}

#[test]
fn pipfile_lock_trusts_only_packages_indexed_on_a_pypi_source() {
    let (packages, notes, complete) = run(py::pipfile, PIPFILE);
    assert!(complete);
    assert_eq!(
        pairs(&packages),
        ["flask-login 0.6.3", "pytest 8.0.0", "requests 2.31.0"]
    );
    // The private index, the package with no index, and the git package.
    assert_eq!(
        notes,
        ["Pipfile.lock packages from another index, a git repository, or a path were not sent: 3."]
    );
}

#[test]
fn pipfile_lock_with_only_pypi_sources_sends_unindexed_packages() {
    let text = r#"{"_meta":{"sources":[{"name":"pypi","url":"https://pypi.org/simple"}]},
        "default":{"requests":{"version":"==2.31.0"}},"develop":{}}"#;
    let (packages, notes, complete) = run(py::pipfile, text);
    assert!(complete && notes.is_empty());
    assert_eq!(pairs(&packages), ["requests 2.31.0"]);
    let no_sources = r#"{"default":{"requests":{"version":"==2.31.0"}}}"#;
    let (packages, notes, _) = run(py::pipfile, no_sources);
    assert!(packages.is_empty(), "no source list, no proof it is PyPI");
    assert_eq!(notes.len(), 1);
}

#[test]
fn malformed_python_lockfiles_are_incomplete_not_fatal() {
    for parse in [py::poetry, py::uv, py::pdm, py::pipfile] {
        for text in ["", "this is = not [ toml or json", "[1, 2]"] {
            let (packages, _, complete) = run(parse, text);
            assert!(packages.is_empty() && !complete, "{text:?}");
        }
    }
}

#[test]
fn python_names_are_normalised_the_same_way_in_every_file() {
    assert_eq!(py::pypi_name("Zope.Interface"), "zope-interface");
    assert_eq!(py::pypi_name("Flask_Login"), "flask-login");
    assert_eq!(py::pypi_name("a-_.b"), "a-b");
    assert_eq!(py::pypi_name("Typing_Extensions"), "typing-extensions");
}

#[test]
fn each_python_fixture_is_read_under_its_real_file_name() {
    let scratch = Scratch::new("py-names");
    let all = [
        ("poetry.lock", POETRY, 3),
        ("uv.lock", UV, 2),
        ("pdm.lock", PDM, 2),
        ("Pipfile.lock", PIPFILE, 3),
    ];
    for (name, text, count) in all {
        let root = scratch.project(&format!("p-{name}"), &[(name, text)]);
        let found = read(&root);
        assert_eq!(found.packages.len(), count, "{name}");
        assert_eq!(found.files, [name]);
        assert!(found.notes.iter().all(|note| note.starts_with(name)));
    }
}
