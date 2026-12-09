use super::*;

#[test]
fn default_sequence_is_username_tab_password() {
    assert_eq!(
        parse_sequence(DEFAULT_SEQUENCE).unwrap(),
        vec![Step::Username, Step::Tab, Step::Password]
    );
}

#[test]
fn tokens_are_case_insensitive_and_text_is_kept() {
    let steps = parse_sequence("a{username}{Tab}{PASSWORD}{enter}z").unwrap();
    assert_eq!(
        steps,
        vec![
            Step::Text("a".into()),
            Step::Username,
            Step::Tab,
            Step::Password,
            Step::Enter,
            Step::Text("z".into()),
        ]
    );
}

#[test]
fn delay_is_parsed_and_capped() {
    assert_eq!(
        parse_sequence("{DELAY 250}").unwrap(),
        vec![Step::Delay(250)]
    );
    assert_eq!(
        parse_sequence("{delay 99999}").unwrap(),
        vec![Step::Delay(5000)]
    );
    assert!(parse_sequence("{DELAY}").is_err());
    assert!(parse_sequence("{DELAY x}").is_err());
    assert!(parse_sequence("{DELAY 1 2}").is_err());
}

#[test]
fn literal_braces() {
    assert_eq!(
        parse_sequence("{{}x{}}").unwrap(),
        vec![Step::Text("{x}".into())]
    );
}

#[test]
fn bad_tokens_and_unclosed_braces_fail() {
    assert!(parse_sequence("{NOPE}").is_err());
    assert!(parse_sequence("{USERNAME").is_err());
    assert!(parse_sequence("{TAB 1}").is_err());
    assert!(parse_sequence("{}").is_err());
}

#[test]
fn empty_and_plain_text() {
    assert!(parse_sequence("").unwrap().is_empty());
    assert_eq!(
        parse_sequence("héllo }").unwrap(),
        vec![Step::Text("héllo }".into())]
    );
}
