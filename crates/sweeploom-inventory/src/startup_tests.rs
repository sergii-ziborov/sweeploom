//! Pure startup parsers plus a non-destructive live smoke test.

use std::path::PathBuf;

use crate::{StartupScope, StartupSource, executable_path, first_command, parse_scheduled_tasks};

#[test]
fn startup_logon_task_reads_uri_scope_command_and_arguments() {
    let xml = r#"<Tasks><Task><RegistrationInfo><URI>\Example</URI><Description>Example task</Description></RegistrationInfo>
<Principals><Principal><UserId>S-1-5-21-1</UserId></Principal></Principals>
<Settings><Enabled>true</Enabled></Settings><Triggers><LogonTrigger /></Triggers>
<Actions><Exec><Command>C:\Apps\example.exe</Command><Arguments>--background</Arguments></Exec></Actions>
</Task></Tasks>"#;
    let rows = parse_scheduled_tasks(xml).unwrap();
    assert_eq!(rows.len(), 1);
    let row = &rows[0];
    assert_eq!(row.id, "task:\\Example");
    assert_eq!(row.name, "\\Example");
    assert_eq!(row.source, StartupSource::ScheduledTask);
    assert_eq!(row.scope, StartupScope::User);
    assert!(row.enabled);
    assert_eq!(
        row.command.as_deref(),
        Some("C:\\Apps\\example.exe --background")
    );
    assert_eq!(row.path, Some(PathBuf::from("C:\\Apps\\example.exe")));
    assert_eq!(row.description.as_deref(), Some("Example task"));
}

#[test]
fn startup_time_trigger_is_excluded_and_boot_is_system_scope() {
    let time = r#"<Tasks><Task><RegistrationInfo><URI>\Later</URI></RegistrationInfo><Triggers><TimeTrigger /></Triggers><Actions><Exec><Command>C:\Apps\later.exe</Command></Exec></Actions></Task></Tasks>"#;
    assert!(parse_scheduled_tasks(time).unwrap().is_empty());

    let boot = r#"<Tasks><Task><RegistrationInfo><URI>\Boot</URI></RegistrationInfo><Settings><Enabled>false</Enabled></Settings><Triggers><BootTrigger /></Triggers><Actions><Exec><Command>C:\Apps\boot.exe</Command></Exec></Actions></Task></Tasks>"#;
    let rows = parse_scheduled_tasks(boot).unwrap();
    assert_eq!(rows.len(), 1);
    assert_eq!(rows[0].scope, StartupScope::System);
    assert!(!rows[0].enabled);
}

#[test]
fn startup_commands_keep_quoted_paths_and_resolve_absolute_targets() {
    assert_eq!(
        first_command(r#"  "C:\Program Files\Example\app.exe" --silent"#),
        r#"C:\Program Files\Example\app.exe"#
    );
    assert_eq!(
        first_command("C:\\Apps\\app.exe --silent"),
        "C:\\Apps\\app.exe"
    );
    assert_eq!(
        executable_path(r#""C:\Program Files\Example\app.exe" --silent"#),
        Some(PathBuf::from("C:\\Program Files\\Example\\app.exe"))
    );
    assert!(executable_path("example.exe --silent").is_none());
}

#[test]
fn startup_task_actions_have_stable_distinct_identities() {
    let xml = r#"<Tasks><Task><RegistrationInfo><URI>\Two</URI></RegistrationInfo><Triggers><LogonTrigger /></Triggers><Actions><Exec><Command>C:\Apps\one.exe</Command></Exec><Exec><Command>C:\Apps\two.exe</Command></Exec></Actions></Task></Tasks>"#;
    let rows = parse_scheduled_tasks(xml).unwrap();
    assert_eq!(rows.len(), 2);
    assert_ne!(rows[0].id, rows[1].id);
    assert!(rows.iter().all(|row| row.id.starts_with("task:\\Two")));
}

#[test]
fn startup_live_read_is_safe_and_truthful() {
    let report = crate::startup_inventory();
    assert!(report.captured_at.elapsed().is_ok());
    for row in report.entries {
        assert!(!row.id.is_empty());
        assert!(!row.name.is_empty());
    }
}
