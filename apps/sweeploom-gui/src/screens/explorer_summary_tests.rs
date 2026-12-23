use super::unread_text;

#[test]
fn the_folder_wording_counts_listed_folders_and_the_rest_is_other() {
    let text = unread_text(40, 142).unwrap();
    assert!(text.starts_with("40 folders could not be read · 102 other items failed"));
}

#[test]
fn a_full_list_says_so() {
    let cap = sweeploom_storage::MAX_UNREAD_LISTED;
    let text = unread_text(cap, cap as u64).unwrap();
    assert!(text.starts_with("200+ folders could not be read"), "{text}");
}

#[test]
fn an_older_scan_knows_only_a_count_and_a_clean_one_says_nothing() {
    assert!(
        unread_text(0, 3)
            .unwrap()
            .starts_with("3 items could not be read")
    );
    assert_eq!(unread_text(0, 0), None);
    assert!(
        unread_text(1, 1)
            .unwrap()
            .starts_with("1 folder could not be read")
    );
}
