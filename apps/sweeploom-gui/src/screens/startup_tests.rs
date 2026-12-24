//! Startup row-model tests with explicit paths, never image-name guesses.

use std::path::PathBuf;
use std::time::{Duration, SystemTime};

use sweeploom_core::{NetworkSnapshot, ProcessKey, ProcessSafetyClass, ProcessSnapshot};
use sweeploom_inventory::{StartupEntry, StartupScope, StartupSource};

use super::*;

fn process(pid: u32, name: &str, exe: Option<&str>) -> ProcessSnapshot {
    ProcessSnapshot {
        key: ProcessKey::new(pid, Some(SystemTime::UNIX_EPOCH)),
        pid,
        parent: None,
        name: name.to_owned(),
        exe: exe.map(PathBuf::from),
        cwd: None,
        command: Vec::new(),
        started_at: Some(SystemTime::UNIX_EPOCH),
        runtime: Duration::ZERO,
        rss_bytes: 2048,
        virtual_bytes: 0,
        cpu_percent: 25.0,
        accumulated_cpu_ms: 0,
        disk_read_delta: 100,
        disk_write_delta: 50,
        network: NetworkSnapshot {
            byte_rate_available: true,
            observed_rx_bytes: 1000,
            observed_tx_bytes: 2000,
            ..NetworkSnapshot::default()
        },
        project: None,
        session: None,
        safety_class: ProcessSafetyClass::UserApp,
    }
}

fn entry(id: &str, command: Option<&str>) -> StartupEntry {
    StartupEntry {
        id: id.to_owned(),
        name: format!("Entry {id}"),
        source: StartupSource::RegistryRun,
        scope: StartupScope::User,
        enabled: true,
        command: command.map(str::to_owned),
        path: None,
        description: None,
    }
}

#[test]
fn startup_rows_match_only_normalized_absolute_executables() {
    let entries = vec![
        entry(
            "quoted",
            Some(r#""C:\Program Files\Example\app.exe" --token abc"#),
        ),
        entry("name-only", Some("app.exe --silent")),
        entry("missing", None),
    ];
    let processes = vec![process(
        42,
        "app.exe",
        Some(r"c:\program files\example\APP.EXE"),
    )];
    let rows = collect(&entries, &processes);
    assert_eq!(rows[0].process.as_ref().map(|p| p.pid), Some(42));
    assert!(
        rows[1].process.is_none(),
        "an image name alone is ambiguous"
    );
    assert!(rows[2].process.is_none());
}

#[test]
fn startup_rows_redact_commands_and_keep_missing_targets() {
    let entries = vec![entry("secret", Some("app.exe --password hunter2"))];
    let rows = collect(&entries, &[]);
    assert_eq!(rows[0].command, "app.exe --password …");
    assert!(rows[0].process.is_none());
}

#[test]
fn startup_rows_sort_stably_and_group_by_source_or_scope() {
    let mut second = entry("b", None);
    second.scope = StartupScope::System;
    let mut third = entry("c", None);
    third.source = StartupSource::ScheduledTask;
    let entries = vec![entry("a", Some(r"C:\Example\a.exe")), second, third];
    let rows = collect(
        &entries,
        &[process(42, "a.exe", Some(r"C:\Example\a.exe"))],
    );
    let sort = crate::sort::Sort {
        col: crate::sort::Col::Name,
        desc: false,
    };
    let by_source = lines(&rows, StartupGroup::Source, sort);
    let by_scope = lines(&rows, StartupGroup::Scope, sort);
    let groups: Vec<_> = by_source
        .iter()
        .filter_map(|line| match line {
            StartupLine::Group {
                title,
                count,
                running,
            } => Some((title.as_str(), *count, *running)),
            _ => None,
        })
        .collect();
    assert_eq!(groups, vec![("Registry · Run", 2, 1), ("Scheduled task", 1, 0)]);
    assert!(matches!(by_source.first(), Some(StartupLine::Group { .. })));
    let scope_groups: Vec<_> = by_scope
        .iter()
        .filter_map(|line| match line {
            StartupLine::Group {
                title,
                count,
                running,
            } => Some((title.as_str(), *count, *running)),
            _ => None,
        })
        .collect();
    assert_eq!(scope_groups, vec![("System", 1, 0), ("User", 2, 1)]);
}

#[test]
fn scheduled_task_names_are_short_and_readable() {
    let mut task = entry("task", None);
    task.source = StartupSource::ScheduledTask;
    task.name = r"\GoogleUser\GoogleUpdater\GoogleUpdaterTaskUser-{96A0FBFB-DCDA-4122}".to_owned();
    assert_eq!(display_name(&task), "Google Updater");

    task.name = r"\Microsoft\Windows\AppID\VerifiedPublisherCertStoreCheck".to_owned();
    assert_eq!(display_name(&task), "Verified Publisher Cert Store Check");

    task.name = "GoogleUpdaterTaskUser160.0.8193.0".to_owned();
    assert_eq!(display_name(&task), "Google Updater");
}

#[test]
fn startup_names_and_subtitles_favor_recognizable_application_details() {
    let mut plaud = entry("plaud", Some(r#""C:\Program Files\Plaud\Plaud.exe""#));
    plaud.name = "ai.plaud.desktop.plaud".to_owned();
    plaud.description = Some("Starts from HKCU\\Run.".to_owned());
    let rows = collect(&[plaud], &[]);
    assert_eq!(display_name(&rows[0].entry), "Plaud");
    assert_eq!(subtitle(&rows[0]), "Plaud.exe");

    let mut described = entry("described", None);
    described.description = Some("Keeps your local notes synchronized.".to_owned());
    let rows = collect(&[described], &[]);
    assert_eq!(subtitle(&rows[0]), "Keeps your local notes synchronized.");
    assert_eq!(secondary_label(StartupGroup::Source), "Scope");
    assert_eq!(secondary_label(StartupGroup::Scope), "Source");
}
