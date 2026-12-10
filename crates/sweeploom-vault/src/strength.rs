//! Password strength without a dependency. Owner: A1.
//!
//! Base bits are `length × log2(charset)`. A character that repeats the previous one, or
//! continues an alphabet, digit or keyboard-row sequence, counts 1 bit. A year 1900-2099
//! counts 7 bits in all. A common password (embedded list) scores 0.

/// Common passwords, one per line, lower case.
const COMMON: &str = include_str!("common_1000.txt");
const ROWS: [&str; 4] = ["qwertyuiop", "asdfghjkl", "zxcvbnm", "1234567890"];

/// Strength of one secret.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Strength {
    /// 0 (very weak) to 4 (very strong).
    pub score: u8,
    /// Estimated bits.
    pub bits: f32,
    /// "Very weak", "Weak", "Fair", "Strong" or "Very strong".
    pub label: &'static str,
}

/// Estimate the strength of `secret`.
#[must_use]
pub fn strength(secret: &str) -> Strength {
    let bits = estimate(secret);
    let (score, label) = if bits < 28.0 {
        (0, "Very weak")
    } else if bits < 36.0 {
        (1, "Weak")
    } else if bits < 60.0 {
        (2, "Fair")
    } else if bits < 80.0 {
        (3, "Strong")
    } else {
        (4, "Very strong")
    };
    Strength { score, bits, label }
}

fn is_common(lower: &str) -> bool {
    COMMON.lines().any(|line| line.trim() == lower)
}

#[allow(clippy::cast_precision_loss)]
fn estimate(secret: &str) -> f32 {
    let chars: Vec<char> = secret.chars().collect();
    if chars.is_empty() {
        return 0.0;
    }
    let lower = secret.to_lowercase();
    if is_common(&lower) {
        return 0.0;
    }
    let per_char = (charset(&chars) as f32).log2();
    let years = year_mask(&chars);
    let mut bits = 0.0;
    for at in 0..chars.len() {
        bits += if years[at] {
            7.0 / 4.0
        } else if at > 0 && predictable(chars[at - 1], chars[at]) {
            1.0
        } else {
            per_char
        };
    }
    let base = lower.trim_end_matches(|ch: char| !ch.is_alphabetic());
    if base.chars().count() >= 4 && base.len() < lower.len() && is_common(base) {
        bits = bits.min(24.0);
    }
    bits
}

fn charset(chars: &[char]) -> u32 {
    let mut size = 0;
    if chars.iter().any(char::is_ascii_lowercase) {
        size += 26;
    }
    if chars.iter().any(char::is_ascii_uppercase) {
        size += 26;
    }
    if chars.iter().any(char::is_ascii_digit) {
        size += 10;
    }
    if chars
        .iter()
        .any(|ch| ch.is_ascii() && !ch.is_ascii_alphanumeric())
    {
        size += 33;
    }
    if chars.iter().any(|ch| !ch.is_ascii()) {
        size += 100;
    }
    size
}

fn predictable(before: char, now: char) -> bool {
    if before == now {
        return true;
    }
    let (a, b) = (before.to_ascii_lowercase(), now.to_ascii_lowercase());
    let same_kind = (a.is_ascii_lowercase() && b.is_ascii_lowercase())
        || (a.is_ascii_digit() && b.is_ascii_digit());
    if same_kind && (u32::from(a)).abs_diff(u32::from(b)) == 1 {
        return true;
    }
    ROWS.iter().any(|row| {
        let (Some(x), Some(y)) = (row.find(a), row.find(b)) else {
            return false;
        };
        x.abs_diff(y) == 1
    })
}

/// Characters that belong to a year 1900-2099.
fn year_mask(chars: &[char]) -> Vec<bool> {
    let mut mask = vec![false; chars.len()];
    let mut at = 0;
    while at + 4 <= chars.len() {
        let window = &chars[at..at + 4];
        let year = window.iter().all(char::is_ascii_digit)
            && matches!((window[0], window[1]), ('1', '9') | ('2', '0'));
        if year {
            mask[at..at + 4].fill(true);
            at += 4;
        } else {
            at += 1;
        }
    }
    mask
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn common_passwords_score_zero() {
        for text in ["password", "123456", "Password", "qwerty", "iloveyou", ""] {
            assert_eq!(strength(text).score, 0, "{text}");
        }
        assert_eq!(strength("password").label, "Very weak");
        assert!(strength("Password2024!").score <= 1);
    }

    #[test]
    fn random_passwords_score_high() {
        let long = strength("x7#Kq9!vB2$mZp4&Lw8@");
        assert_eq!(long.score, 4, "{long:?}");
        assert_eq!(long.label, "Very strong");
        assert!(strength("correct-horse-battery-staple").score >= 3);
        for _ in 0..50 {
            let made = crate::generate(&crate::GenSpec::default());
            assert_eq!(strength(&made).score, 4);
        }
    }

    #[test]
    fn repeats_sequences_and_years_lower_the_estimate() {
        let mixed = strength("k8f3m1x9q2");
        let repeated = strength("k8f3mmmmmm");
        assert!(repeated.score < mixed.score, "{mixed:?} {repeated:?}");
        assert!(strength("abcdefgh").bits < strength("ahcxefqh").bits);
        assert!(strength("asdfghjk").bits < strength("aqdmgzjv").bits);
        assert!(strength("kq1987").bits < strength("kq1x8z").bits);
        assert!(strength("admin123").score == 0);
    }
}
