//! A fake OSV for tests: no test opens a connection.
//!
//! Package names starting `vuln` get one advisory `GHSA-<name>`, `rustsec`
//! an informational one, and `gone` a withdrawn one. Anything else is clean.

use std::sync::Mutex;
use std::sync::atomic::{AtomicBool, AtomicUsize, Ordering};
use std::time::Duration;

use serde_json::Value;

use crate::ask::Net;
use crate::cache::OsvCache;
use crate::model::PkgKey;
use crate::scale::{Budget, QueryOutcome, query_with};

pub(crate) const T0: u64 = 1_700_000_000;

#[derive(Default)]
pub(crate) struct Fake {
    pub posts: Mutex<Vec<String>>,
    pub gets: AtomicUsize,
    /// A request whose body contains this text fails every time.
    pub poison: Option<&'static str>,
    pub flaky_first: AtomicBool,
    pub offline: AtomicBool,
    pub modified: Mutex<String>,
    pub max_in_flight: AtomicUsize,
    pub in_flight: AtomicUsize,
}

impl Fake {
    pub(crate) fn new() -> Self {
        let fake = Self::default();
        *fake.modified.lock().unwrap() = "2024-01-01T00:00:00Z".to_owned();
        fake
    }

    fn post(&self, body: &str) -> Result<String, String> {
        let now = self.in_flight.fetch_add(1, Ordering::SeqCst) + 1;
        self.max_in_flight.fetch_max(now, Ordering::SeqCst);
        std::thread::sleep(Duration::from_millis(20));
        self.in_flight.fetch_sub(1, Ordering::SeqCst);
        self.posts.lock().unwrap().push(body.to_owned());
        if self.offline.load(Ordering::SeqCst) || self.poison.is_some_and(|p| body.contains(p)) {
            return Err("curl: (28) Operation timed out".to_owned());
        }
        if self.flaky_first.swap(false, Ordering::SeqCst) {
            return Err("curl: (56) reset".to_owned());
        }
        let doc: Value = serde_json::from_str(body).unwrap();
        let modified = self.modified.lock().unwrap().clone();
        let results: Vec<Value> = doc["queries"]
            .as_array()
            .unwrap()
            .iter()
            .map(|query| {
                let name = query["package"]["name"].as_str().unwrap();
                match name.split('-').next().unwrap_or("") {
                    "vuln" | "rustsec" | "gone" => serde_json::json!({
                        "vulns": [{"id": format!("GHSA-{name}"), "modified": modified}]
                    }),
                    _ => serde_json::json!({}),
                }
            })
            .collect();
        Ok(serde_json::json!({ "results": results }).to_string())
    }

    fn get(&self, url: &str) -> Result<String, String> {
        self.gets.fetch_add(1, Ordering::SeqCst);
        if self.offline.load(Ordering::SeqCst) {
            return Err("offline".to_owned());
        }
        let id = url.rsplit('/').next().unwrap();
        let modified = self.modified.lock().unwrap().clone();
        let mut doc = serde_json::json!({
            "id": id, "summary": format!("About {id}"), "modified": modified,
            "published": "2023-12-01T00:00:00Z", "aliases": ["CVE-2024-0001"],
            "database_specific": {"severity": "HIGH"},
            "severity": [{"type": "CVSS_V3", "score": "CVSS:3.1/AV:N/AC:L/PR:N/UI:N/S:U/C:H/I:H/A:H"}],
        });
        if id.contains("rustsec") {
            doc["database_specific"] = serde_json::json!({"informational": "unmaintained"});
        }
        if id.contains("gone") {
            doc["withdrawn"] = Value::String("2024-02-02T00:00:00Z".to_owned());
        }
        Ok(doc.to_string())
    }

    pub(crate) fn run(
        &self,
        keys: &[PkgKey],
        cache: &mut OsvCache,
        budget: &Budget,
        now: u64,
    ) -> QueryOutcome {
        self.run_stoppable(keys, cache, budget, &AtomicBool::new(false), now)
    }

    pub(crate) fn run_stoppable(
        &self,
        keys: &[PkgKey],
        cache: &mut OsvCache,
        budget: &Budget,
        stop: &AtomicBool,
        now: u64,
    ) -> QueryOutcome {
        let post = |_: &str, body: &str| self.post(body);
        let get = |url: &str| self.get(url);
        let net = Net {
            post: &post,
            get: &get,
        };
        query_with(keys, cache, budget, stop, &net, now)
    }

    pub(crate) fn post_count(&self) -> usize {
        self.posts.lock().unwrap().len()
    }

    pub(crate) fn get_count(&self) -> usize {
        self.gets.load(Ordering::SeqCst)
    }
}

pub(crate) fn key(name: &str) -> PkgKey {
    PkgKey::new("crates.io", name, "1.0.0").unwrap()
}

pub(crate) fn keys(count: usize) -> Vec<PkgKey> {
    (0..count).map(|i| key(&format!("pkg{i}"))).collect()
}

/// The default budget with no wait before a retry.
pub(crate) fn fast() -> Budget {
    Budget {
        retry_delay: Duration::ZERO,
        ..Budget::default()
    }
}
