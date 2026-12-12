//! Generator tests: exact length, every set present, look-alikes left out, word list use.

use super::*;

fn has(text: &str, set: &str) -> bool {
    text.chars().any(|ch| set.contains(ch))
}

#[test]
fn defaults_are_the_spec_defaults() {
    let random = GenSpec::default();
    assert_eq!(random.length, 20);
    assert!(random.upper && random.lower && random.digits && random.symbols);
    assert!(!random.avoid_ambiguous);
    let words = WordSpec::default();
    assert_eq!((words.words, words.separator), (5, '-'));
    assert!(words.capitalize && !words.digit);
}

#[test]
fn length_is_exact_and_every_enabled_set_appears() {
    for length in [8_u8, 9, 20, 64] {
        let text = generate(&GenSpec {
            length,
            ..GenSpec::default()
        });
        assert_eq!(text.chars().count(), usize::from(length));
        for set in [UPPER, LOWER, DIGITS, SYMBOLS] {
            assert!(has(&text, set), "{set} missing");
        }
    }
    let digits_only = generate(&GenSpec {
        length: 12,
        upper: false,
        lower: false,
        digits: true,
        symbols: false,
        avoid_ambiguous: false,
    });
    assert!(digits_only.chars().all(|ch| ch.is_ascii_digit()));
    assert_eq!(
        generate(&GenSpec {
            length: 2,
            ..GenSpec::default()
        })
        .len(),
        8
    );
    assert_eq!(
        generate(&GenSpec {
            length: 200,
            ..GenSpec::default()
        })
        .len(),
        64
    );
}

#[test]
fn look_alikes_can_be_left_out() {
    let spec = GenSpec {
        length: 64,
        avoid_ambiguous: true,
        ..GenSpec::default()
    };
    for _ in 0..200 {
        let text = generate(&spec);
        assert!(!has(&text, AMBIGUOUS), "{}", text.as_str());
    }
}

#[test]
fn ten_thousand_draws_never_miss_a_set() {
    let spec = GenSpec {
        length: 8,
        ..GenSpec::default()
    };
    for _ in 0..10_000 {
        let text = generate(&spec);
        assert!(
            has(&text, UPPER) && has(&text, LOWER) && has(&text, DIGITS) && has(&text, SYMBOLS)
        );
    }
}

#[test]
fn passphrases_use_n_words_from_the_list() {
    let list = words();
    assert_eq!(list.len(), 1296);
    for count in [3_u8, 5, 10] {
        let text = passphrase(&WordSpec {
            words: count,
            separator: ' ',
            capitalize: false,
            digit: false,
        });
        let parts: Vec<&str> = text.split(' ').collect();
        assert_eq!(parts.len(), usize::from(count));
        assert!(
            parts.iter().all(|part| list.contains(part)),
            "{}",
            text.as_str()
        );
    }
    let fancy = passphrase(&WordSpec {
        words: 4,
        separator: '-',
        capitalize: true,
        digit: true,
    });
    assert!(fancy.split('-').filter(|part| !part.is_empty()).count() >= 4);
    assert_eq!(fancy.chars().filter(char::is_ascii_digit).count(), 1);
    assert!(fancy.chars().next().unwrap().is_ascii_uppercase());
}
