//! Password and passphrase generator. Owner: A1.
//!
//! **Stub.** The specs and signatures are final; the stub returns an empty string.

use zeroize::Zeroizing;

/// Random password settings.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct GenSpec {
    /// Length, 8 to 64.
    pub length: u8,
    /// Include upper-case letters.
    pub upper: bool,
    /// Include lower-case letters.
    pub lower: bool,
    /// Include digits.
    pub digits: bool,
    /// Include symbols.
    pub symbols: bool,
    /// Leave out look-alikes (`Il1O0`).
    pub avoid_ambiguous: bool,
}

impl Default for GenSpec {
    fn default() -> Self {
        Self {
            length: 20,
            upper: true,
            lower: true,
            digits: true,
            symbols: true,
            avoid_ambiguous: false,
        }
    }
}

/// Passphrase settings.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct WordSpec {
    /// Words, 3 to 10.
    pub words: u8,
    /// Separator.
    pub separator: char,
    /// Capitalize each word.
    pub capitalize: bool,
    /// Append a digit.
    pub digit: bool,
}

impl Default for WordSpec {
    fn default() -> Self {
        Self {
            words: 5,
            separator: '-',
            capitalize: true,
            digit: false,
        }
    }
}

/// A random password.
#[must_use]
pub fn generate(_spec: &GenSpec) -> Zeroizing<String> {
    Zeroizing::new(String::new())
}

/// A passphrase of random words.
#[must_use]
pub fn passphrase(_spec: &WordSpec) -> Zeroizing<String> {
    Zeroizing::new(String::new())
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn defaults_are_the_spec_defaults() {
        let random = GenSpec::default();
        assert_eq!(random.length, 20);
        assert!(random.upper && random.lower && random.digits && random.symbols);
        assert!(!random.avoid_ambiguous);
        let words = WordSpec::default();
        assert_eq!((words.words, words.separator), (5, '-'));
        assert!(words.capitalize && !words.digit);
        assert!(generate(&random).is_empty() && passphrase(&words).is_empty());
    }
}
