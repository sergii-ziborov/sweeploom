//! Password strength. Owner: A1.
//!
//! **Stub.** The result type is final; the stub scores everything 0.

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
pub fn strength(_secret: &str) -> Strength {
    Strength {
        score: 0,
        bits: 0.0,
        label: "Very weak",
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn the_stub_scores_zero() {
        assert_eq!(strength("anything").score, 0);
    }
}
