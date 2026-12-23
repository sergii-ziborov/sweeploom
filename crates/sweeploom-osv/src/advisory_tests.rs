use super::*;

fn pkg(ecosystem: &str, version: &str) -> Package {
    Package {
        name: "jinja2".to_owned(),
        version: version.to_owned(),
        ecosystem: ecosystem.to_owned(),
        source: "pip".to_owned(),
    }
}

#[test]
fn descriptions_and_safe_references_are_bounded() {
    let long = "x".repeat(20_100);
    let text = format!(
        r#"{{"id":"GHSA-1","details":"First line\nSecond line",
        "references":[{{"url":"https://example.com/advisory"}},
        {{"url":"http://example.com/source"}},{{"url":"file:///etc/passwd"}},
        {{"url":"javascript:alert(1)"}},{{"url":"https://bad.example/a b"}}],
        "summary":"{long}"}}"#
    );
    let detail = parse(&text).expect("advisory");
    assert_eq!(detail.description, "First line\nSecond line");
    assert_eq!(
        detail.references,
        ["https://example.com/advisory", "http://example.com/source"]
    );
    let long = parse(&format!(r#"{{"details":"{long}"}}"#)).unwrap();
    assert_eq!(long.description.chars().count(), 20_000);
}

#[test]
fn descriptions_and_references_survive_the_cache_round_trip() {
    let detail = parse(
        r#"{"id":"GHSA-1","details":"Long description",
        "references":[{"url":"https://example.com/advisory"}]}"#,
    )
    .unwrap();
    let text = serde_json::to_string(&detail).unwrap();
    let back: Advisory = serde_json::from_str(&text).unwrap();
    assert_eq!(back.description, "Long description");
    assert_eq!(back.references, ["https://example.com/advisory"]);
    assert_eq!(back, detail);
}

#[test]
fn summary_is_kept_and_a_cvss_vector_is_not_a_severity_word() {
    let detail =
        parse(r#"{"summary":"Example advisory","database_specific":{"severity":"CVSS:3.1/AV:N"}}"#)
            .expect("advisory");
    assert_eq!(detail.summary, "Example advisory");
    assert!(detail.severity.is_empty());
    let detail =
        parse(r#"{"summary":"x","database_specific":{"severity":"HIGH"}}"#).expect("advisory");
    assert_eq!(detail.severity, "HIGH");
    assert_eq!(detail.band(), Severity::High);
    let detail = parse(r#"{"database_specific":{"severity":"MODERATE"}}"#).expect("advisory");
    assert_eq!(detail.severity, "MEDIUM");
}

#[test]
fn fixes_are_for_the_matched_package_and_version() {
    let detail = parse(
        r#"{
        "affected": [
            {"package":{"name":"jinja2","ecosystem":"npm"},"ranges":[
                {"type":"SEMVER","events":[{"fixed":"1.1.0"},{"fixed":"1.2.1"},{"fixed":"1.2.1"}]},
                {"type":"GIT","events":[{"fixed":"4d53b39"}]}
            ]},
            {"package":{"name":"jinja2","ecosystem":"PyPI"},"ranges":[
                {"type":"ECOSYSTEM","events":[{"fixed":"5.0.0"}]}
            ]},
            {"package":{"name":"other","ecosystem":"npm"},"ranges":[
                {"type":"SEMVER","events":[{"fixed":"6.0.0"}]}
            ]}
        ]}"#,
    )
    .expect("advisory");
    assert_eq!(detail.fixes(&pkg("npm", "1.2.0")), ["1.2.1"]);
    assert_eq!(detail.fixed_in("PyPI", "jinja2", "2.4.1"), ["5.0.0"]);
    assert!(detail.fixed_in("PyPI", "nothing", "2.4.1").is_empty());
}

#[test]
fn a_vector_without_a_word_gives_the_band_and_keeps_the_vector() {
    let text = r#"{"id":"GHSA-x","severity":[
        {"type":"CVSS_V4","score":"CVSS:4.0/AV:N/AC:L/AT:N/PR:N/UI:N/VC:H/VI:H/VA:H/SC:N/SI:N/SA:N"},
        {"type":"CVSS_V3","score":"CVSS:3.1/AV:N/AC:L/PR:N/UI:N/S:U/C:H/I:H/A:H"}]}"#;
    let detail = parse(text).expect("advisory");
    assert_eq!(detail.severity, "CRITICAL");
    assert_eq!(
        detail.cvss.as_deref(),
        Some("CVSS:3.1/AV:N/AC:L/PR:N/UI:N/S:U/C:H/I:H/A:H")
    );
}

#[test]
fn a_v4_only_vector_is_shown_but_has_no_severity() {
    let text = r#"{"severity":[{"type":"CVSS_V4","score":"CVSS:4.0/AV:N/AC:L/AT:N/PR:N/UI:N/VC:H/VI:H/VA:H/SC:N/SI:N/SA:N"}]}"#;
    let detail = parse(text).expect("advisory");
    assert!(detail.severity.is_empty());
    assert!(detail.cvss.as_deref().unwrap().starts_with("CVSS:4.0"));
}

#[test]
fn the_database_word_wins_over_the_vector() {
    let text = r#"{"database_specific":{"severity":"LOW"},
        "severity":[{"type":"CVSS_V3","score":"CVSS:3.1/AV:N/AC:L/PR:N/UI:N/S:U/C:H/I:H/A:H"}]}"#;
    assert_eq!(parse(text).unwrap().severity, "LOW");
}

#[test]
fn aliases_dates_and_withdrawn_are_read() {
    let text = r#"{"id":"GHSA-1","aliases":["CVE-2024-1","bad id with spaces","../x"],
        "published":"2024-01-01T00:00:00Z","modified":"2024-02-02T00:00:00Z",
        "withdrawn":"2024-03-03T00:00:00Z"}"#;
    let detail = parse(text).expect("advisory");
    assert_eq!(detail.aliases, ["CVE-2024-1"]);
    assert_eq!(detail.published, "2024-01-01T00:00:00Z");
    assert_eq!(detail.modified, "2024-02-02T00:00:00Z");
    assert!(detail.withdrawn);
    assert!(!parse(r#"{"id":"GHSA-2"}"#).unwrap().withdrawn);
}

#[test]
fn rustsec_informational_advisories_are_not_vulnerabilities() {
    for word in ["unmaintained", "unsound", "notice"] {
        let text = format!(
            r#"{{"id":"RUSTSEC-2020-1","database_specific":{{"informational":"{word}"}}}}"#
        );
        assert_eq!(parse(&text).unwrap().kind, Kind::Unmaintained, "{word}");
    }
    assert_eq!(
        parse(r#"{"id":"RUSTSEC-2020-2","database_specific":{}}"#)
            .unwrap()
            .kind,
        Kind::Vulnerability
    );
}

#[test]
fn an_advisory_survives_the_cache_round_trip() {
    let detail = parse(
        r#"{"id":"GHSA-1","summary":"s","aliases":["CVE-1"],"affected":[
        {"package":{"name":"a","ecosystem":"npm"},"ranges":[{"type":"SEMVER","events":[{"fixed":"2.0.0"}]}]}]}"#,
    )
    .unwrap();
    let text = serde_json::to_string(&detail).unwrap();
    let back: Advisory = serde_json::from_str(&text).unwrap();
    assert_eq!(back, detail);
    assert_eq!(back.fixed_in("npm", "a", "1.0.0"), ["2.0.0"]);
}
