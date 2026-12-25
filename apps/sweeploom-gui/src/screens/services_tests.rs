//! Service row-model tests, especially shared svchost accounting.

use std::path::PathBuf;
use std::time::{Duration, SystemTime};

use sweeploom_core::{NetworkSnapshot, ProcessKey, ProcessSafetyClass, ProcessSnapshot};
use sweeploom_inventory::{ServiceRecord, ServiceStatus, StartType};

use super::*;

fn process(pid: u32) -> ProcessSnapshot {
    ProcessSnapshot {
        key: ProcessKey::new(pid, Some(SystemTime::UNIX_EPOCH)),
        pid,
        parent: None,
        name: "svchost.exe".to_owned(),
        exe: Some(PathBuf::from(r"C:\Windows\System32\svchost.exe")),
        cwd: None,
        command: Vec::new(),
        started_at: Some(SystemTime::UNIX_EPOCH),
        runtime: Duration::ZERO,
        rss_bytes: 4096,
        virtual_bytes: 0,
        cpu_percent: 12.5,
        accumulated_cpu_ms: 0,
        disk_read_delta: 100,
        disk_write_delta: 50,
        network: NetworkSnapshot::default(),
        project: None,
        session: None,
        safety_class: ProcessSafetyClass::SystemService,
    }
}

fn service(name: &str, pid: u32) -> ServiceRecord {
    ServiceRecord {
        name: name.to_owned(),
        display_name: format!("Display {name}"),
        status: if pid == 0 {
            ServiceStatus::Stopped
        } else {
            ServiceStatus::Running
        },
        start_type: StartType::Manual,
        pid,
        command: String::new(),
        account: "LocalSystem".to_owned(),
        dependencies: Vec::new(),
        description: String::new(),
    }
}

#[test]
fn services_rows_share_one_host_total_without_double_counting() {
    let records = vec![
        service("One", 100),
        service("Two", 100),
        service("Solo", 200),
    ];
    let processes = vec![process(100), process(200)];
    let rows = collect(&records, &processes);
    assert!(rows[0].shared_host && rows[1].shared_host);
    assert!(!rows[2].shared_host);
    assert_eq!(rows[0].host.as_ref().map(|host| host.rss_bytes), Some(4096));
    assert_eq!(rows[1].host.as_ref().map(|host| host.rss_bytes), Some(4096));

    let sort = crate::sort::Sort {
        col: crate::sort::Col::Name,
        desc: false,
    };
    let grouped = lines(&rows, ServiceGroup::Host, sort);
    let host_groups: Vec<_> = grouped
        .iter()
        .filter_map(|line| match line {
            ServiceLine::Group {
                host: Some(host), ..
            } => Some(host),
            _ => None,
        })
        .collect();
    assert_eq!(host_groups.len(), 2);
    assert_eq!(host_groups.iter().filter(|host| host.pid == 100).count(), 1);
}

#[test]
fn service_groups_report_running_members_alongside_their_total() {
    let records = vec![
        service("One", 100),
        service("Two", 100),
        service("Stopped", 0),
    ];
    let rows = collect(&records, &[process(100)]);
    let sort = crate::sort::Sort {
        col: crate::sort::Col::Name,
        desc: false,
    };
    let groups: Vec<_> = lines(&rows, ServiceGroup::Status, sort)
        .into_iter()
        .filter_map(|line| match line {
            ServiceLine::Group {
                title,
                count,
                running,
                ..
            } => Some((title, count, running)),
            ServiceLine::Row(_) => None,
        })
        .collect();
    assert_eq!(
        groups,
        vec![("Running".to_owned(), 2, 2), ("Stopped".to_owned(), 1, 0),]
    );
}

#[test]
fn services_rows_stopped_services_have_no_process_metrics() {
    let rows = collect(&[service("Stopped", 0)], &[]);
    assert!(rows[0].host.is_none());
    assert!(!rows[0].shared_host);
}
