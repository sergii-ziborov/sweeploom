use super::*;

#[test]
fn v3_scores_match_the_published_examples() {
    // Heartbleed-class network RCE, scope unchanged: 9.8.
    assert_eq!(
        base_score("CVSS:3.1/AV:N/AC:L/PR:N/UI:N/S:U/C:H/I:H/A:H"),
        Some(9.8)
    );
    assert_eq!(
        base_score("CVSS:3.1/AV:N/AC:L/PR:N/UI:N/S:C/C:H/I:H/A:H"),
        Some(10.0)
    );
    assert_eq!(
        base_score("CVSS:3.1/AV:N/AC:L/PR:N/UI:R/S:C/C:L/I:L/A:N"),
        Some(6.1)
    );
    assert_eq!(
        base_score("CVSS:3.0/AV:L/AC:L/PR:L/UI:N/S:U/C:H/I:N/A:N"),
        Some(5.5)
    );
    assert_eq!(
        base_score("CVSS:3.1/AV:N/AC:L/PR:N/UI:N/S:U/C:N/I:N/A:N"),
        Some(0.0)
    );
}

#[test]
fn v2_scores_match_the_published_examples() {
    assert_eq!(base_score("AV:N/AC:L/Au:N/C:P/I:P/A:P"), Some(7.5));
    assert_eq!(base_score("AV:N/AC:L/Au:N/C:C/I:C/A:C"), Some(10.0));
    assert_eq!(base_score("AV:L/AC:H/Au:N/C:N/I:N/A:N"), Some(0.0));
}

#[test]
fn a_vector_becomes_a_severity_band() {
    assert_eq!(
        band("CVSS:3.1/AV:N/AC:L/PR:N/UI:N/S:U/C:H/I:H/A:H"),
        Severity::Critical
    );
    assert_eq!(
        band("CVSS:3.1/AV:N/AC:L/PR:N/UI:R/S:C/C:L/I:L/A:N"),
        Severity::Medium
    );
    assert_eq!(
        band("CVSS:3.1/AV:L/AC:H/PR:H/UI:R/S:U/C:L/I:N/A:N"),
        Severity::Low
    );
    assert_eq!(band("AV:N/AC:L/Au:N/C:P/I:P/A:P"), Severity::High);
}

#[test]
fn band_edges_follow_the_cvss_table() {
    assert_eq!(Severity::from_score(0.0), Severity::Unknown);
    assert_eq!(Severity::from_score(0.1), Severity::Low);
    assert_eq!(Severity::from_score(3.9), Severity::Low);
    assert_eq!(Severity::from_score(4.0), Severity::Medium);
    assert_eq!(Severity::from_score(6.9), Severity::Medium);
    assert_eq!(Severity::from_score(7.0), Severity::High);
    assert_eq!(Severity::from_score(8.9), Severity::High);
    assert_eq!(Severity::from_score(9.0), Severity::Critical);
    assert!(Severity::High.is_serious() && Severity::Critical.is_serious());
    assert!(!Severity::Medium.is_serious());
}

#[test]
fn v4_and_garbage_have_no_band() {
    let v4 = "CVSS:4.0/AV:N/AC:L/AT:N/PR:N/UI:N/VC:H/VI:H/VA:H/SC:N/SI:N/SA:N";
    assert_eq!(band(v4), Severity::Unknown);
    assert_eq!(band(""), Severity::Unknown);
    assert_eq!(band("CVSS:3.1/AV:N"), Severity::Unknown);
    assert_eq!(
        band("CVSS:3.1/AV:X/AC:L/PR:N/UI:N/S:U/C:H/I:H/A:H"),
        Severity::Unknown
    );
}

#[test]
fn database_words_map_to_bands() {
    assert_eq!(Severity::from_word("moderate"), Some(Severity::Medium));
    assert_eq!(Severity::from_word(" HIGH "), Some(Severity::High));
    assert_eq!(Severity::from_word("CVSS:3.1/AV:N"), None);
    assert_eq!(Severity::Critical.label(), "CRITICAL");
    assert_eq!(Severity::Unknown.label(), "");
}
