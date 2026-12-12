//! Tests of the import state.

use super::*;

#[test]
fn statuses_are_counted() {
    let list = [
        RowStatus::New,
        RowStatus::New,
        RowStatus::Duplicate,
        RowStatus::PasswordDiffers,
        RowStatus::Invalid("empty"),
    ];
    assert_eq!(
        totals(&list),
        Totals {
            new: 2,
            duplicate: 1,
            differs: 1,
            invalid: 1
        }
    );
}

#[test]
fn hosts_lose_scheme_path_port_and_www() {
    assert_eq!(host_of("https://www.github.com/login?x=1"), "github.com");
    assert_eq!(host_of("http://user@192.168.1.1:8080/a"), "192.168.1.1");
    assert_eq!(host_of("example.com"), "example.com");
    assert_eq!(host_of(""), "");
}

#[test]
fn only_csv_files_are_taken_from_a_drop() {
    assert!(is_csv(Path::new("C:\\a\\Chrome Passwords.CSV")));
    assert!(!is_csv(Path::new("notes.txt")));
    assert!(!is_csv(Path::new("noext")));
}

#[test]
fn closing_keeps_the_file_for_the_bin_offer_and_drops_the_rows() {
    let mut import = Import {
        file: Some(PathBuf::from("x.csv")),
        ..Import::default()
    };
    import.parsed("Chrome or Edge", Vec::new(), Vec::new());
    assert_eq!(import.shown(), 1);
    import.close();
    assert_eq!(import.shown(), 0);
    assert!(!import.is_open());
    assert!(import.file().is_some());
}
