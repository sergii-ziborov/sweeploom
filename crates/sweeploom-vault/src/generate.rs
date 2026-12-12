//! Password and passphrase generator. Owner: A1.
//!
//! Uses the OS random source. `gen_range` samples without modulo bias.

use rand::Rng;
use rand::rngs::OsRng;
use zeroize::Zeroizing;

/// EFF short wordlist 1 (1,296 words, CC BY 3.0, Electronic Frontier Foundation).
const WORDS: &str = include_str!("wordlist_eff_short.txt");

const UPPER: &str = "ABCDEFGHIJKLMNOPQRSTUVWXYZ";
const LOWER: &str = "abcdefghijklmnopqrstuvwxyz";
const DIGITS: &str = "0123456789";
const SYMBOLS: &str = "!@#$%^&*()-_=+[]{};:,.?/~";
const AMBIGUOUS: &str = "Il1O0";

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

fn pick<T: Copy>(from: &[T]) -> T {
    from[OsRng.gen_range(0..from.len())]
}

/// A random password with at least one character from every enabled set. With no set
/// enabled, lower-case letters are used.
#[must_use]
pub fn generate(spec: &GenSpec) -> Zeroizing<String> {
    let length = usize::from(spec.length.clamp(8, 64));
    let chosen = [
        (spec.upper, UPPER),
        (spec.lower, LOWER),
        (spec.digits, DIGITS),
        (spec.symbols, SYMBOLS),
    ];
    let mut sets: Vec<Vec<char>> = chosen
        .iter()
        .filter(|(on, _)| *on)
        .map(|(_, set)| {
            set.chars()
                .filter(|ch| !(spec.avoid_ambiguous && AMBIGUOUS.contains(*ch)))
                .collect()
        })
        .collect();
    if sets.is_empty() {
        sets.push(LOWER.chars().collect());
    }
    let all: Vec<char> = sets.iter().flatten().copied().collect();
    let mut out: Zeroizing<Vec<char>> = Zeroizing::new(Vec::with_capacity(length));
    out.extend(sets.iter().map(|set| pick(set)));
    while out.len() < length {
        out.push(pick(&all));
    }
    for at in (1..out.len()).rev() {
        let other = OsRng.gen_range(0..=at);
        out.swap(at, other);
    }
    Zeroizing::new(out.iter().collect())
}

/// The embedded word list.
pub(crate) fn words() -> Vec<&'static str> {
    WORDS
        .lines()
        .map(str::trim)
        .filter(|word| !word.is_empty())
        .collect()
}

/// A passphrase of random words. "Add a digit" appends one digit to a random word.
#[must_use]
pub fn passphrase(spec: &WordSpec) -> Zeroizing<String> {
    let list = words();
    let count = usize::from(spec.words.clamp(3, 10));
    let mut chosen: Vec<Zeroizing<String>> = (0..count)
        .map(|_| {
            let word = pick(&list);
            let mut text = String::with_capacity(word.len() + 1);
            let mut letters = word.chars();
            if spec.capitalize
                && let Some(first) = letters.next()
            {
                text.extend(first.to_uppercase());
            }
            text.extend(letters);
            Zeroizing::new(text)
        })
        .collect();
    if spec.digit {
        let at = OsRng.gen_range(0..chosen.len());
        chosen[at].push(char::from(b'0' + OsRng.gen_range(0..10_u8)));
    }
    let mut out = Zeroizing::new(String::new());
    for (at, word) in chosen.iter().enumerate() {
        if at > 0 {
            out.push(spec.separator);
        }
        out.push_str(word);
    }
    out
}

#[cfg(test)]
#[path = "generate_tests.rs"]
mod tests;
