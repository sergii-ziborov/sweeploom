//! Read-only local startup and service inventory. No report leaves the process.

mod service_descriptions;
mod services;
mod startup;
mod startup_files;
#[cfg(windows)]
mod startup_registry;
mod startup_tasks;
#[cfg(windows)]
mod services_win;

pub use service_descriptions::service_explanation;
pub use startup::{
    StartupEntry, StartupReport, StartupScope, StartupSource, executable_path, first_command,
    startup_inventory,
};
pub use startup_tasks::parse_scheduled_tasks;
pub use services::{
    ServiceRecord, ServiceReport, ServiceStatus, StartType, decode_multi_sz, service_inventory,
};


#[cfg(test)]
#[path = "startup_tests.rs"]
mod startup_tests;
