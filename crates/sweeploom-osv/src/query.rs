//! JSON for `POST /v1/querybatch`. Only name, ecosystem and version are sent.

use serde_json::Value;

use crate::model::{Package, PkgKey};

/// Something a query can name: a package name, its ecosystem and version.
pub(crate) trait Ident {
    fn name(&self) -> &str;
    fn version(&self) -> &str;
    fn ecosystem(&self) -> &str;
}

impl Ident for Package {
    fn name(&self) -> &str {
        &self.name
    }
    fn version(&self) -> &str {
        &self.version
    }
    fn ecosystem(&self) -> &str {
        &self.ecosystem
    }
}

impl Ident for PkgKey {
    fn name(&self) -> &str {
        &self.name
    }
    fn version(&self) -> &str {
        &self.version
    }
    fn ecosystem(&self) -> &str {
        &self.ecosystem
    }
}

pub(crate) struct Slot {
    pub ids: Vec<String>,
    /// `(id, modified)` for the ids that came with a modified time.
    pub modified: Vec<(String, String)>,
    pub next: Option<String>,
}

pub(crate) fn body<T: Ident>(packages: &[(&T, Option<&str>)]) -> String {
    let queries: Vec<Value> = packages
        .iter()
        .map(|(pkg, token)| {
            let mut query = serde_json::json!({
                "version": pkg.version(),
                "package": {"name": pkg.name(), "ecosystem": pkg.ecosystem()}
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
    let vulns = item
        .get("vulns")
        .and_then(Value::as_array)
        .map_or(&[][..], Vec::as_slice);
    let ids = vulns
        .iter()
        .filter_map(|vuln| vuln.get("id").and_then(Value::as_str).map(str::to_owned))
        .collect();
    let modified = vulns
        .iter()
        .filter_map(|vuln| {
            let id = vuln.get("id").and_then(Value::as_str)?;
            let at = vuln.get("modified").and_then(Value::as_str)?;
            Some((id.to_owned(), at.to_owned()))
        })
        .collect();
    let next = item
        .get("next_page_token")
        .and_then(Value::as_str)
        .filter(|token| !token.is_empty())
        .map(str::to_owned);
    Slot {
        ids,
        modified,
        next,
    }
}

#[cfg(test)]
mod tests {
    use super::{body, parse_batch};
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
        assert_eq!(
            slots[0].modified,
            [("GHSA-1".to_owned(), "2024-01-01T00:00:00Z".to_owned())]
        );
        assert!(slots[1].ids.is_empty());
        assert!(slots[0].next.is_none());
    }
}
