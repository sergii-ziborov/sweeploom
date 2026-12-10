use super::*;

fn c(path: &str) -> String {
    canon_str(&crate::watch::fixtures::demo(path), true)
}

#[test]
fn canonical_paths_strip_the_long_prefix_and_lower_case() {
    assert_eq!(
        canon_str(r"\\?\C:\Windows\System32\svchost.exe", true),
        r"c:\windows\system32\svchost.exe"
    );
    assert_eq!(
        canon_str(r"\\?\UNC\server\share\x.exe", true),
        r"\\server\share\x.exe"
    );
    assert_eq!(canon_str("C:/Tools/x.exe", true), r"c:\tools\x.exe");
    assert_eq!(canon_str("/usr/bin/", false), "/usr/bin");
}

#[test]
fn odd_places_are_temp_downloads_and_caches_but_not_installed_apps() {
    let places = Places::demo();
    for odd in [
        r"%L%\Temp\x.exe",
        r"~\Downloads\x.exe",
        r"%L%\Microsoft\Windows\INetCache\IE\x.exe",
    ] {
        assert!(places.odd_place(&c(odd)), "{odd}");
    }
    assert!(places.odd_place(&c(r"%L%\Google\Chrome\User Data\Default\Cache\x.exe")));
    for fine in [
        r"%L%\Programs\Microsoft VS Code\Code.exe",
        r"%L%\Microsoft\OneDrive\OneDrive.exe",
        r"C:\Program Files\WindowsApps\x\x.exe",
        r"%L%\Discord\app-1.0.9172\Discord.exe",
        r"C:\Program Files\App\app.exe",
    ] {
        assert!(!places.odd_place(&c(fine)), "{fine}");
    }
}

#[test]
fn installer_names_and_unpack_folders_are_recognised() {
    let places = Places::demo();
    for exe in [
        r"~\Downloads\rustup-init.exe",
        r"~\Downloads\vs_community.exe",
        r"~\Downloads\python-3.12.0-amd64.exe",
        r"%L%\Temp\is-AB12.tmp\setup.tmp",
        r"%L%\Temp\is-AB12.tmp\x.exe",
        r"~\Downloads\Setup.exe",
    ] {
        assert!(places.installer_like(&c(exe)), "{exe}");
    }
    assert!(!places.installer_like(&c(r"~\Downloads\tool.exe")));
}

#[test]
fn build_output_and_dependencies_are_dev_paths() {
    let places = Places::demo();
    for path in [
        r"~\src\app\target\debug\app.exe",
        r"~\src\web\node_modules\esbuild\esbuild.exe",
        r"~\src\py\.venv\Scripts\python.exe",
        r"~\src\cs\bin\Release\net8.0\cs.exe",
        r"%L%\Temp\go-build1234\b001\exe\x.exe",
    ] {
        assert!(places.dev_path(&c(path)), "{path}");
    }
    assert!(!places.dev_path(&c(r"~\Downloads\targeted.exe")));
}

#[test]
fn document_folders_follow_known_folder_move() {
    let places = Places::demo();
    assert!(places.in_docs(&c(r"~\OneDrive - Org\Documents\a.docx")));
    assert!(places.in_docs(&c(r"~\Desktop\a.txt")));
    assert!(!places.in_docs(&c(r"~\Documents2\a.docx")));
}

#[test]
fn system_is_decided_by_path() {
    let places = Places::demo();
    assert!(places.system(&c(r"C:\Windows\System32\svchost.exe")));
    assert!(places.system(&c(
        r"C:\ProgramData\Microsoft\Windows Defender\Platform\4.18.1\MsMpEng.exe"
    )));
    assert!(!places.system(&c(r"%R%\svchost.exe")));
    assert!(places.install_root(&c(r"C:\Program Files\App\app.exe")));
    assert!(!places.install_root(&c(r"%R%\App\app.exe")));
}

#[test]
fn version_folders_normalise() {
    assert_eq!(
        normalize_versions(r"c:\a\app-1.0.9172\b.exe", '\\'),
        r"c:\a\app-*\b.exe"
    );
    assert_eq!(
        normalize_versions(r"c:\chrome\application\131.0.6778.86\x", '\\'),
        r"c:\chrome\application\*\x"
    );
    assert_eq!(normalize_versions(r"c:\a\v2\b.exe", '\\'), r"c:\a\v2\b.exe");
    assert_eq!(norm_name("Chrome.EXE"), "chrome");
}
