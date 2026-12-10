//! F.1 rule tests: every rule has positive and negative cases, fed at a real
//! sample cadence under the demo profile.

#[path = "rules_app_tests.rs"]
mod app;
#[path = "rules_app2_tests.rs"]
mod app2;
#[path = "rules_app_more_tests.rs"]
mod app_more;
#[path = "engine_tests.rs"]
mod engine;
#[path = "rules_file_tests.rs"]
mod file;
#[path = "identity_tests.rs"]
mod identity;
#[path = "rules_mass_tests.rs"]
mod mass;
#[path = "rules_net_tests.rs"]
mod net;
#[path = "rules_persist_tests.rs"]
mod persist;
#[path = "rules_rate_tests.rs"]
mod rate;
