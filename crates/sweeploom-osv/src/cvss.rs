//! Severity bands, and the CVSS base score of a vector, with no network.
//!
//! OSV often gives only a vector such as `CVSS:3.1/AV:N/AC:L/...` and no
//! severity word. This reads CVSS v3.x and v2 vectors. CVSS v4 needs lookup
//! tables this crate does not carry, so a v4 vector gives no band.

use std::collections::HashMap;

/// How bad an advisory is, from the database word or a CVSS base score.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, PartialOrd, Ord, Hash)]
pub enum Severity {
    /// No word and no usable vector.
    #[default]
    Unknown,
    /// CVSS 0.1 to 3.9.
    Low,
    /// CVSS 4.0 to 6.9.
    Medium,
    /// CVSS 7.0 to 8.9.
    High,
    /// CVSS 9.0 to 10.0.
    Critical,
}

impl Severity {
    /// The band of a CVSS base score. Zero has no impact, so it is `Unknown`.
    #[must_use]
    pub fn from_score(score: f64) -> Self {
        match score {
            s if s >= 9.0 => Self::Critical,
            s if s >= 7.0 => Self::High,
            s if s >= 4.0 => Self::Medium,
            s if s > 0.0 => Self::Low,
            _ => Self::Unknown,
        }
    }

    /// A database word such as `HIGH` or `MODERATE`, in any case.
    #[must_use]
    pub fn from_word(word: &str) -> Option<Self> {
        match word.trim().to_ascii_uppercase().as_str() {
            "CRITICAL" => Some(Self::Critical),
            "HIGH" => Some(Self::High),
            "MODERATE" | "MEDIUM" => Some(Self::Medium),
            "LOW" => Some(Self::Low),
            _ => None,
        }
    }

    /// Upper-case label, or an empty string for `Unknown`.
    #[must_use]
    pub fn label(self) -> &'static str {
        match self {
            Self::Unknown => "",
            Self::Low => "LOW",
            Self::Medium => "MEDIUM",
            Self::High => "HIGH",
            Self::Critical => "CRITICAL",
        }
    }

    /// High or Critical: the bands that raise an alert.
    #[must_use]
    pub fn is_serious(self) -> bool {
        self >= Self::High
    }
}

/// The severity band of a CVSS vector, or `Unknown` when it cannot be scored.
#[must_use]
pub fn band(vector: &str) -> Severity {
    base_score(vector).map_or(Severity::Unknown, Severity::from_score)
}

/// The CVSS base score of a v3.0, v3.1 or v2 vector.
#[must_use]
pub fn base_score(vector: &str) -> Option<f64> {
    let vector = vector.trim();
    if vector.starts_with("CVSS:3.") {
        v3(vector)
    } else if vector.starts_with("CVSS:") {
        None
    } else {
        v2(vector)
    }
}

fn metrics(vector: &str) -> HashMap<&str, &str> {
    vector
        .split('/')
        .filter_map(|part| part.split_once(':'))
        .collect()
}

fn pick(map: &HashMap<&str, &str>, key: &str, table: &[(&str, f64)]) -> Option<f64> {
    let value = map.get(key)?;
    table
        .iter()
        .find(|(name, _)| name == value)
        .map(|(_, weight)| *weight)
}

fn v3(vector: &str) -> Option<f64> {
    let map = metrics(vector);
    let changed = match *map.get("S")? {
        "U" => false,
        "C" => true,
        _ => return None,
    };
    let cia = [("H", 0.56), ("L", 0.22), ("N", 0.0)];
    let privileges = if changed {
        [("N", 0.85), ("L", 0.68), ("H", 0.5)]
    } else {
        [("N", 0.85), ("L", 0.62), ("H", 0.27)]
    };
    let exploit =
        8.22 * pick(
            &map,
            "AV",
            &[("N", 0.85), ("A", 0.62), ("L", 0.55), ("P", 0.2)],
        )? * pick(&map, "AC", &[("L", 0.77), ("H", 0.44)])?
            * pick(&map, "PR", &privileges)?
            * pick(&map, "UI", &[("N", 0.85), ("R", 0.62)])?;
    let c = pick(&map, "C", &cia)?;
    let i = pick(&map, "I", &cia)?;
    let a = pick(&map, "A", &cia)?;
    let iss = 1.0 - (1.0 - c) * (1.0 - i) * (1.0 - a);
    let impact = if changed {
        7.52 * (iss - 0.029) - 3.25 * (iss - 0.02).powi(15)
    } else {
        6.42 * iss
    };
    if impact <= 0.0 {
        return Some(0.0);
    }
    let raw = if changed {
        1.08 * (impact + exploit)
    } else {
        impact + exploit
    };
    Some(round_up(raw.min(10.0)))
}

/// CVSS 3.1 round-up: the smallest one-decimal value not below `value`.
fn round_up(value: f64) -> f64 {
    let scaled = (value * 100_000.0).round() as i64;
    if scaled % 10_000 == 0 {
        scaled as f64 / 100_000.0
    } else {
        ((scaled / 10_000) + 1) as f64 / 10.0
    }
}

fn v2(vector: &str) -> Option<f64> {
    let map = metrics(vector);
    let cia = [("N", 0.0), ("P", 0.275), ("C", 0.660)];
    let c = pick(&map, "C", &cia)?;
    let i = pick(&map, "I", &cia)?;
    let a = pick(&map, "A", &cia)?;
    let impact = 10.41 * (1.0 - (1.0 - c) * (1.0 - i) * (1.0 - a));
    let exploit = 20.0
        * pick(&map, "AV", &[("L", 0.395), ("A", 0.646), ("N", 1.0)])?
        * pick(&map, "AC", &[("H", 0.35), ("M", 0.61), ("L", 0.71)])?
        * pick(&map, "Au", &[("M", 0.45), ("S", 0.56), ("N", 0.704)])?;
    let factor = if impact == 0.0 { 0.0 } else { 1.176 };
    let score = ((0.6 * impact) + (0.4 * exploit) - 1.5) * factor;
    Some((score * 10.0).round() / 10.0)
}

#[cfg(test)]
#[path = "cvss_tests.rs"]
mod tests;
