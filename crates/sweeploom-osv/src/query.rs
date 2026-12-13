//! JSON for `POST /v1/querybatch`, and the small fields we show from an advisory.

use serde_json::Value;

use crate::model::Package;

pub(crate) struct Slot {
    pub ids: Vec<String>,
    pub next: Option<String>,
}

pub(crate) fn body(packages: &[(&Package, Option<&str>)]) -> String {
    let queries: Vec<Value> = packages
        .iter()
        .map(|(pkg, token)| {
            let mut query = serde_json::json!({
                "version": pkg.version,
                "package": {"name": pkg.name, "ecosystem": pkg.ecosystem}
            });
            if let Some(token) = token {
                query["page_token"] = Value::String((*token).to_owned());
            }
            query
        })
        .collect();
    serde_json::json!({"queries": queries}).to_string()
}

pub(crate) fn parse_batch(text: &str) -> Result<Vec<Slot>, String> {
    let value: Value = serde_json::from_str(text).map_err(|error| error.to_string())?;
    let results = value
        .get("results")
        .and_then(Value::as_array)
        .ok_or_else(|| "OSV returned no results".to_owned())?;
    Ok(results.iter().map(slot_of).collect())
}

fn slot_of(item: &Value) -> Slot {
    let ids = item
        .get("vulns")
        .and_then(Value::as_array)
        .map(|list| {
            list.iter()
                .filter_map(|vuln| vuln.get("id").and_then(Value::as_str).map(str::to_owned))
                .collect()
        })
        .unwrap_or_default();
    let next = item
        .get("next_page_token")
        .and_then(Value::as_str)
        .filter(|token| !token.is_empty())
        .map(str::to_owned);
    Slot { ids, next }
}

pub(crate) struct Advisory {
    pub summary: String,
    pub severity: String,
    affected: Vec<Value>,
}

pub(crate) fn advisory(text: &str) -> Option<Advisory> {
    let value = serde_json::from_str::<Value>(text).ok()?;
    if !value.is_object() {
        return None;
    }
    Some(Advisory {
        summary: value
            .get("summary")
            .and_then(Value::as_str)
            .unwrap_or("")
            .trim()
            .to_owned(),
        severity: severity_word(&value),
        affected: value
            .get("affected")
            .and_then(Value::as_array)
            .cloned()
            .unwrap_or_default(),
    })
}

impl Advisory {
    pub(crate) fn fixes(&self, package: &Package) -> Vec<String> {
        let version = semver::Version::parse(&package.version).ok();
        let mut fixed = Vec::new();
        for record in &self.affected {
            let same_name =
                record.pointer("/package/name").and_then(Value::as_str) == Some(&package.name);
            let same_ecosystem = record.pointer("/package/ecosystem").and_then(Value::as_str)
                == Some(&package.ecosystem);
            if !same_name || !same_ecosystem {
                continue;
            }
            for range in list(record, "ranges") {
                let kind = range.get("type").and_then(Value::as_str);
                if !matches!(kind, Some("SEMVER" | "ECOSYSTEM")) {
                    continue;
                }
                for event in list(range, "events") {
                    let Some(release) = event.get("fixed").and_then(Value::as_str) else {
                        continue;
                    };
                    let newer = version.as_ref().is_none_or(|installed| {
                        semver::Version::parse(release).map_or(kind != Some("SEMVER"), |next| {
                            next.cmp_precedence(installed).is_gt()
                        })
                    });
                    if newer
                        && crate::model::version_ok(release)
                        && !fixed.iter().any(|item| item == release)
                    {
                        fixed.push(release.to_owned());
                    }
                }
            }
        }
        fixed
    }
}

fn list<'a>(value: &'a Value, key: &str) -> &'a [Value] {
    value
        .get(key)
        .and_then(Value::as_array)
        .map_or(&[], Vec::as_slice)
}

fn severity_word(value: &Value) -> String {
    let Some(text) = value
        .pointer("/database_specific/severity")
        .and_then(Value::as_str)
    else {
        return String::new();
    };
    let text = text.trim();
    if text.is_empty() || text.len() > 24 || text.contains('/') {
        String::new()
    } else {
        text.to_owned()
    }
}

#[cfg(test)]
mod tests {
    use super::{advisory, body, parse_batch};
    use crate::model::Package;

    fn pkg() -> Package {
        Package {
            name: "jinja2".to_owned(),
            version: "2.4.1".to_owned(),
            ecosystem: "PyPI".to_owned(),
            source: "pip".to_owned(),
        }
    }

    #[test]
    fn query_sends_name_version_and_ecosystem_only() {
        let package = pkg();
        let text = body(&[(&package, None)]);
        assert!(text.contains("\"jinja2\""));
        assert!(text.contains("\"2.4.1\""));
        assert!(text.contains("\"PyPI\""));
        assert!(!text.contains("path"));
        assert!(!text.contains('/'));
    }

    #[test]
    fn batch_ids_keep_query_order() {
        let text = r#"{"results":[{"vulns":[{"id":"GHSA-1","modified":"2024-01-01T00:00:00Z"}]},{"vulns":[]}]}"#;
        let slots = parse_batch(text).expect("batch");
        assert_eq!(slots[0].ids, vec!["GHSA-1".to_owned()]);
        assert!(slots[1].ids.is_empty());
        assert!(slots[0].next.is_none());
    }

    #[test]
    fn summary_is_kept_and_a_cvss_vector_is_not_a_severity_word() {
        let detail = advisory(
            r#"{"summary":"Example advisory","database_specific":{"severity":"CVSS:3.1/AV:N"}}"#,
        )
        .expect("advisory");
        assert_eq!(detail.summary, "Example advisory");
        assert!(detail.severity.is_empty());
        let detail = advisory(r#"{"summary":"x","database_specific":{"severity":"HIGH"}}"#)
            .expect("advisory");
        assert_eq!(detail.severity, "HIGH");
    }

    #[test]
    fn fixes_are_for_the_matched_package_and_version() {
        let mut package = pkg();
        package.ecosystem = "npm".to_owned();
        package.version = "1.2.0".to_owned();
        let detail = advisory(r#"{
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
            ]}"#).expect("advisory");
        assert_eq!(detail.fixes(&package), ["1.2.1"]);
    }
}
