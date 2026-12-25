//! Service rows, shared-host attribution and stable grouping.

use std::cmp::Ordering;
use std::collections::HashMap;

use sweeploom_core::ProcessSnapshot;
use sweeploom_inventory::ServiceRecord;

use crate::sort::{Col, Sort};

#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub(crate) enum ServiceGroup {
    #[default]
    Status,
    Host,
}

#[derive(Clone, Debug)]
pub(crate) struct ServiceRow {
    pub(crate) service: ServiceRecord,
    pub(crate) host: Option<ProcessSnapshot>,
    pub(crate) shared_host: bool,
    pub(crate) command: String,
}

#[derive(Clone, Debug)]
pub(crate) enum ServiceLine {
    Group {
        title: String,
        host: Option<Box<ProcessSnapshot>>,
        count: usize,
        running: usize,
    },
    Row(Box<ServiceRow>),
}

pub(crate) fn collect(records: &[ServiceRecord], processes: &[ProcessSnapshot]) -> Vec<ServiceRow> {
    let mut occupants: HashMap<u32, usize> = HashMap::new();
    for service in records.iter().filter(|service| service.pid != 0) {
        *occupants.entry(service.pid).or_default() += 1;
    }
    records
        .iter()
        .map(|service| {
            let host = (service.pid != 0)
                .then(|| {
                    processes
                        .iter()
                        .find(|process| process.pid == service.pid)
                        .cloned()
                })
                .flatten();
            ServiceRow {
                service: service.clone(),
                host,
                shared_host: occupants.get(&service.pid).copied().unwrap_or(0) > 1,
                command: crate::watch::redact::command(&service.command),
            }
        })
        .collect()
}

pub(crate) fn lines(rows: &[ServiceRow], group: ServiceGroup, sort: Sort) -> Vec<ServiceLine> {
    let mut ordered = rows.to_vec();
    ordered.sort_by(|left, right| {
        let group_order = match group {
            ServiceGroup::Status => status_rank(left).cmp(&status_rank(right)),
            ServiceGroup::Host => left.service.pid.cmp(&right.service.pid),
        };
        let order = match sort.col {
            Col::Name => left
                .service
                .display_name
                .to_lowercase()
                .cmp(&right.service.display_name.to_lowercase()),
            Col::Size => metric(left, |process| process.rss_bytes)
                .cmp(&metric(right, |process| process.rss_bytes)),
            Col::Cpu => metric(left, |process| process.cpu_percent)
                .total_cmp(&metric(right, |process| process.cpu_percent)),
            Col::Pid => left.service.pid.cmp(&right.service.pid),
            Col::Status => left
                .service
                .status
                .label()
                .cmp(right.service.status.label()),
            _ => Ordering::Equal,
        };
        let order = if sort.desc { order.reverse() } else { order };
        group_order.then(order)
    });
    let mut output = Vec::new();
    let mut previous = None;
    let group_of = |row: &ServiceRow| match group {
        ServiceGroup::Status => format!("status:{}", row.service.status.label()),
        ServiceGroup::Host => format!("pid:{}", row.service.pid),
    };
    for row in ordered.iter().cloned() {
        let key = group_of(&row);
        if previous.as_deref() != Some(key.as_str()) {
            let count = ordered
                .iter()
                .filter(|other| group_of(other) == key)
                .count();
            let running = ordered
                .iter()
                .filter(|other| {
                    group_of(other) == key
                        && other.service.status == sweeploom_inventory::ServiceStatus::Running
                })
                .count();
            let (title, host) = match group {
                ServiceGroup::Status => (row.service.status.label().to_owned(), None),
                ServiceGroup::Host if row.service.pid == 0 => ("No running host".to_owned(), None),
                ServiceGroup::Host => (
                    format!(
                        "PID {} · {}{}",
                        row.service.pid,
                        row.host
                            .as_ref()
                            .map_or("Unknown host", |host| host.name.as_str()),
                        if row.shared_host {
                            " · host total"
                        } else {
                            ""
                        }
                    ),
                    row.host.clone().map(Box::new),
                ),
            };
            output.push(ServiceLine::Group {
                title,
                host,
                count,
                running,
            });
            previous = Some(key);
        }
        output.push(ServiceLine::Row(Box::new(row)));
    }
    output
}

fn status_rank(row: &ServiceRow) -> u8 {
    match row.service.status {
        sweeploom_inventory::ServiceStatus::Running => 0,
        sweeploom_inventory::ServiceStatus::Paused => 1,
        sweeploom_inventory::ServiceStatus::Stopped => 2,
        _ => 3,
    }
}

fn metric<T>(row: &ServiceRow, read: impl FnOnce(&ProcessSnapshot) -> T) -> T
where
    T: Default,
{
    row.host.as_ref().map(read).unwrap_or_default()
}

#[cfg(test)]
#[path = "services_tests.rs"]
mod tests;
