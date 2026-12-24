//! Running Windows services by hosting PID, from the shared read-only inventory.

use std::collections::HashMap;

/// Running services by the pid of the process that hosts them.
pub(crate) fn load() -> HashMap<u32, Vec<String>> {
    let mut out: HashMap<u32, Vec<String>> = HashMap::new();
    for service in sweeploom_inventory::service_inventory().services {
        if service.pid != 0 && !service.name.is_empty() {
            out.entry(service.pid).or_default().push(service.name);
        }
    }
    out
}
