//! The small part of an OSV advisory SweepLoom keeps: what is shown, and which
//! releases fix it. The full record is not stored.

use serde::{Deserialize, Serialize};
use serde_json::Value;

use crate::cvss::{self, Severity};
use crate::model::{Package, id_ok, version_ok};

/// How many fixed-range entries one advisory keeps. Distribution advisories
/// can name hundreds of packages; the project ecosystems need only a few.
const MAX_RANGES: usize = 256;
const MAX_ALIASES: usize = 16;
const MAX_DESCRIPTION: usize = 20_000;
const MAX_REFERENCES: usize = 32;
const MAX_REFERENCE: usize = 2_048;

/// What kind of finding an advisory is.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, Serialize, Deserialize)]
pub enum Kind {
    /// A vulnerability in the package.
    #[default]
    Vulnerability,
    /// An informational advisory, such as a RustSec "unmaintained" or
    /// "unsound" notice. The package works as published, but it is old or
    /// should not be relied on. It is not counted as a vulnerability.
    Unmaintained,
}

/// An advisory as far as SweepLoom keeps it. Serialized in the OSV cache.
#[derive(Clone, Debug, Default, PartialEq, Eq, Serialize, Deserialize)]
pub struct Advisory {
    /// OSV id, such as `GHSA-...` or `RUSTSEC-...`.
    #[serde(default)]
    pub id: String,
    /// Short summary.
    #[serde(default)]
    pub summary: String,
    /// Bounded plain-text explanation from OSV's `details` field.
    #[serde(default)]
    pub description: String,
    /// Validated HTTP(S) source references.
    #[serde(default)]
    pub references: Vec<String>,
    /// `LOW`, `MEDIUM`, `HIGH`, `CRITICAL`, or empty when unknown. From the
    /// database word, else the CVSS band.
    #[serde(default)]
    pub severity: String,
    /// The CVSS vector, when OSV gives one.
    #[serde(default)]
    pub cvss: Option<String>,
    /// Other ids for the same issue, such as the CVE.
    #[serde(default)]
    pub aliases: Vec<String>,
    /// RFC 3339 time the advisory was published. Empty when unknown.
    #[serde(default)]
    pub published: String,
    /// RFC 3339 time the advisory was last changed. Empty when unknown.
    #[serde(default)]
    pub modified: String,
    /// Vulnerability or informational.
    #[serde(default)]
    pub kind: Kind,
    /// The database withdrew the advisory. It is not shown.
    #[serde(default)]
    pub withdrawn: bool,
    #[serde(default)]
    ranges: Vec<FixedRange>,
}

#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
struct FixedRange {
    #[serde(default)]
    ecosystem: String,
    #[serde(default)]
    name: String,
    /// `SEMVER` ranges compare as semver; `ECOSYSTEM` ranges as text.
    #[serde(default)]
    semver: bool,
    #[serde(default)]
    fixed: Vec<String>,
}

/// Parse an advisory body from `GET /v1/vulns/{id}`.
pub(crate) fn parse(text: &str) -> Option<Advisory> {
    let value = serde_json::from_str::<Value>(text).ok()?;
    if !value.is_object() {
        return None;
    }
    let (cvss, band) = vector_and_band(&value);
    let word = word_severity(&value);
    let severity = match (word, band) {
        (Some(word), _) => word,
        (None, band) => band.label().to_owned(),
    };
    Some(Advisory {
        id: text_of(&value, "id", 80),
        summary: text_of(&value, "summary", 400),
        description: description_of(&value),
        references: references(&value),
        severity,
        cvss,
        aliases: aliases(&value),
        published: text_of(&value, "published", 40),
        modified: text_of(&value, "modified", 40),
        kind: kind(&value),
        withdrawn: !text_of(&value, "withdrawn", 40).is_empty(),
        ranges: ranges(&value),
    })
}

/// Fetch and parse the record for `id`. `None` when the request or the body fails.
pub(crate) fn fetch(
    get: &(dyn Fn(&str) -> Result<String, String> + Sync),
    id: &str,
) -> Option<Advisory> {
    let body = get(&format!("https://api.osv.dev/v1/vulns/{id}")).ok()?;
    let mut advisory = parse(&body)?;
    id.clone_into(&mut advisory.id);
    Some(advisory)
}

impl Advisory {
    /// The severity as a band. `Unknown` when there is no word and no vector.
    #[must_use]
    pub fn band(&self) -> Severity {
        Severity::from_word(&self.severity).unwrap_or(Severity::Unknown)
    }

    /// Fixed releases for this package in the advisory's OSV ranges.
    pub(crate) fn fixes(&self, package: &Package) -> Vec<String> {
        self.fixed_in(&package.ecosystem, &package.name, &package.version)
    }

    /// Releases that fix this advisory for `name` at `version` in `ecosystem`,
    /// newer than the installed one.
    #[must_use]
    pub fn fixed_in(&self, ecosystem: &str, name: &str, version: &str) -> Vec<String> {
        let installed = semver::Version::parse(version).ok();
        let mut fixed: Vec<String> = Vec::new();
        for range in &self.ranges {
            if range.name != name || range.ecosystem != ecosystem {
                continue;
            }
            for release in &range.fixed {
                let newer = installed.as_ref().is_none_or(|installed| {
                    semver::Version::parse(release)
                        .map_or(!range.semver, |next| next.cmp_precedence(installed).is_gt())
                });
                if newer && !fixed.contains(release) {
                    fixed.push(release.clone());
                }
            }
        }
        fixed
    }
}

fn text_of(value: &Value, key: &str, max: usize) -> String {
    let text = value.get(key).and_then(Value::as_str).unwrap_or("").trim();
    text.chars().filter(|c| !c.is_control()).take(max).collect()
}

fn description_of(value: &Value) -> String {
    value
        .get("details")
        .and_then(Value::as_str)
        .unwrap_or("")
        .trim()
        .chars()
        .filter(|c| !c.is_control() || matches!(c, '\n' | '\t'))
        .take(MAX_DESCRIPTION)
        .collect()
}

fn references(value: &Value) -> Vec<String> {
    array(value, "references")
        .iter()
        .filter_map(reference)
        .take(MAX_REFERENCES)
        .collect()
}

fn reference(value: &Value) -> Option<String> {
    let url = value.get("url")?.as_str()?.trim();
    let (scheme, rest) = url.split_once("://")?;
    let valid = matches!(scheme, "http" | "https")
        && !rest.is_empty()
        && !rest.starts_with(['/', '?', '#'])
        && url.len() <= MAX_REFERENCE
        && !url.chars().any(|c| c.is_control() || c.is_whitespace());
    valid.then(|| url.to_owned())
}

fn word_severity(value: &Value) -> Option<String> {
    let text = value
        .pointer("/database_specific/severity")
        .and_then(Value::as_str)?
        .trim();
    if let Some(band) = Severity::from_word(text) {
        return Some(band.label().to_owned());
    }
    (!text.is_empty() && text.len() <= 24 && !text.contains('/')).then(|| text.to_owned())
}

/// The vector to show and its band. A v3 or v2 vector that scores wins over a
/// v4 one, which this crate cannot score.
fn vector_and_band(value: &Value) -> (Option<String>, Severity) {
    let mut shown: Option<String> = None;
    for entry in value
        .get("severity")
        .and_then(Value::as_array)
        .map_or(&[][..], Vec::as_slice)
    {
        let Some(vector) = entry.get("score").and_then(Value::as_str) else {
            continue;
        };
        let vector = vector.trim();
        if vector.is_empty() || vector.len() > 200 || vector.contains(char::is_control) {
            continue;
        }
        let band = cvss::band(vector);
        if band != Severity::Unknown {
            return (Some(vector.to_owned()), band);
        }
        shown.get_or_insert_with(|| vector.to_owned());
    }
    (shown, Severity::Unknown)
}

fn aliases(value: &Value) -> Vec<String> {
    value
        .get("aliases")
        .and_then(Value::as_array)
        .map_or(&[][..], Vec::as_slice)
        .iter()
        .filter_map(Value::as_str)
        .filter(|alias| id_ok(alias))
        .take(MAX_ALIASES)
        .map(str::to_owned)
        .collect()
}

fn kind(value: &Value) -> Kind {
    let informational = value
        .pointer("/database_specific/informational")
        .and_then(Value::as_str)
        .unwrap_or("");
    if informational.trim().is_empty() {
        Kind::Vulnerability
    } else {
        Kind::Unmaintained
    }
}

fn ranges(value: &Value) -> Vec<FixedRange> {
    let mut out = Vec::new();
    for record in array(value, "affected") {
        let name = record.pointer("/package/name").and_then(Value::as_str);
        let ecosystem = record.pointer("/package/ecosystem").and_then(Value::as_str);
        let (Some(name), Some(ecosystem)) = (name, ecosystem) else {
            continue;
        };
        for range in array(record, "ranges") {
            let kind = range.get("type").and_then(Value::as_str);
            if !matches!(kind, Some("SEMVER" | "ECOSYSTEM")) {
                continue;
            }
            let mut fixed: Vec<String> = Vec::new();
            for event in array(range, "events") {
                if let Some(release) = event.get("fixed").and_then(Value::as_str)
                    && version_ok(release)
                    && !fixed.iter().any(|have| have == release)
                {
                    fixed.push(release.to_owned());
                }
            }
            if !fixed.is_empty() && out.len() < MAX_RANGES {
                out.push(FixedRange {
                    ecosystem: ecosystem.to_owned(),
                    name: name.to_owned(),
                    semver: kind == Some("SEMVER"),
                    fixed,
                });
            }
        }
    }
    out
}

fn array<'a>(value: &'a Value, key: &str) -> &'a [Value] {
    value
        .get(key)
        .and_then(Value::as_array)
        .map_or(&[], Vec::as_slice)
}

#[cfg(test)]
#[path = "advisory_tests.rs"]
mod tests;
