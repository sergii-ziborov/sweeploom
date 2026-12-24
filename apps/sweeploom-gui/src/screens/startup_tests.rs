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
    let entries = vec![entry("a", None), second];
    let rows = collect(&entries, &[]);
    let sort = crate::sort::Sort {
        col: crate::sort::Col::Name,
        desc: false,
    };
    let by_source = lines(&rows, StartupGroup::Source, sort);
    let by_scope = lines(&rows, StartupGroup::Scope, sort);
    assert!(matches!(by_source.first(), Some(StartupLine::Group(_))));
    assert_ne!(by_source.len(), by_scope.len());
}
