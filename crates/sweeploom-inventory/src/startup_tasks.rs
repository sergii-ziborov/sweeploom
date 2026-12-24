//! Windows scheduled tasks that fire at boot or logon, parsed from XML.

use quick_xml::Reader;
use quick_xml::events::Event;

use super::startup::{
    StartupEntry, StartupScope, StartupSource, executable_path,
};

#[derive(Default)]
struct Action {
    command: String,
    arguments: String,
}

#[derive(Default)]
struct Task {
    uri: String,
    description: String,
    enabled: bool,
    user: bool,
    group: bool,
    boot: bool,
    logon: bool,
    actions: Vec<Action>,
    current: Option<Action>,
}

/// Parse the `<Tasks><Task>…` document returned by `schtasks /Query /XML ONE`.
pub fn parse_scheduled_tasks(xml: &str) -> Result<Vec<StartupEntry>, String> {
    let mut reader = Reader::from_str(xml);
    reader.config_mut().trim_text(true);
    let mut stack: Vec<String> = Vec::new();
    let mut task: Option<Task> = None;
    let mut entries = Vec::new();
    loop {
        match reader.read_event() {
            Ok(Event::Start(event)) => {
                let name = String::from_utf8_lossy(event.name().as_ref()).into_owned();
                stack.push(name.clone());
                start_element(&name, &mut task)?;
            }
            Ok(Event::Empty(event)) => {
                let name = String::from_utf8_lossy(event.name().as_ref()).into_owned();
                start_element(&name, &mut task)?;
                if name == "Task"
                    && let Some(fresh) = task.take()
                {
                    finish_task(fresh, &mut entries);
                }
            }
            Ok(Event::Text(event)) => {
                let text = event.decode().map_err(|error| error.to_string())?;
                if let Some(task) = &mut task {
                    text_element(task, &stack, &text);
                }
            }
            Ok(Event::CData(event)) => {
                let text = event.decode().map_err(|error| error.to_string())?;
                if let Some(task) = &mut task {
                    text_element(task, &stack, &text);
                }
            }
            Ok(Event::End(event)) => {
                let name = String::from_utf8_lossy(event.name().as_ref()).into_owned();
                if name == "Exec"
                    && let Some(task) = &mut task
                    && let Some(action) = task.current.take()
                {
                    task.actions.push(action);
                }
                if name == "Task"
                    && let Some(task) = task.take()
                {
                    finish_task(task, &mut entries);
                    if entries.len() > 4096 {
                        return Err("The scheduled-task listing is too large.".to_owned());
                    }
                }
                stack.pop();
            }
            Ok(Event::Eof) => break,
            Ok(_) => {}
            Err(error) => return Err(format!("Scheduled-task XML is invalid: {error}")),
        }
    }
    Ok(entries)
}

fn start_element(name: &str, task: &mut Option<Task>) -> Result<(), String> {
    match name {
        "Task" => {
            if task.is_some() {
                return Err("Nested scheduled tasks are not supported.".to_owned());
            }
            *task = Some(Task {
                enabled: true,
                ..Task::default()
            });
        }
        "LogonTrigger" => {
            if let Some(task) = task {
                task.logon = true;
            }
        }
        "BootTrigger" => {
            if let Some(task) = task {
                task.boot = true;
            }
        }
        "Exec" => {
            if let Some(task) = task {
                task.current = Some(Action::default());
            }
        }
        _ => {}
    }
    Ok(())
}

fn text_element(task: &mut Task, stack: &[String], text: &str) {
    let path = stack.join("/");
    if path.ends_with("/RegistrationInfo/URI") {
        task.uri = text.to_owned();
    } else if path.ends_with("/RegistrationInfo/Description") {
        task.description = text.to_owned();
    } else if path.ends_with("/Settings/Enabled") {
        task.enabled = !text.eq_ignore_ascii_case("false") && text.trim() != "0";
    } else if path.ends_with("/Principals/Principal/UserId") {
        task.user = true;
    } else if path.ends_with("/Principals/Principal/GroupId") {
        task.group = true;
    } else if path.ends_with("/Actions/Exec/Command") {
        if let Some(action) = &mut task.current {
            action.command = text.to_owned();
        }
    } else if path.ends_with("/Actions/Exec/Arguments")
        && let Some(action) = &mut task.current
    {
        action.arguments = text.to_owned();
    }
}

fn finish_task(task: Task, entries: &mut Vec<StartupEntry>) {
    if !(task.boot || task.logon) || task.uri.is_empty() {
        return;
    }
    let scope = if task.boot || task.group || !task.user {
        StartupScope::System
    } else {
        StartupScope::User
    };
    let multiple = task.actions.len() > 1;
    let description = (!task.description.is_empty()).then_some(task.description);
    for (index, action) in task.actions.into_iter().enumerate() {
        if action.command.is_empty() {
            continue;
        }
        let command = if action.arguments.is_empty() {
            action.command
        } else {
            format!("{} {}", action.command, action.arguments)
        };
        entries.push(StartupEntry {
            id: if multiple {
                format!("task:{}#{}", task.uri, index + 1)
            } else {
                format!("task:{}", task.uri)
            },
            name: task.uri.clone(),
            source: StartupSource::ScheduledTask,
            scope,
            enabled: task.enabled,
            path: executable_path(&command),
            command: Some(command),
            description: description.clone(),
        });
    }
}

#[cfg(windows)]
pub(super) fn read(entries: &mut Vec<StartupEntry>, issues: &mut Vec<String>) {
    use std::io::Read;
    use std::os::windows::process::CommandExt;
    use std::process::{Command, Stdio};

    const CREATE_NO_WINDOW: u32 = 0x0800_0000;
    const OUTPUT_MAX: u64 = 16 * 1024 * 1024;
    let spawned = Command::new("schtasks.exe")
        .args(["/Query", "/XML", "ONE"])
        .stdout(Stdio::piped())
        .stderr(Stdio::null())
        .creation_flags(CREATE_NO_WINDOW)
        .spawn();
    let mut child = match spawned {
        Ok(child) => child,
        Err(_) => {
            issues.push("Scheduled tasks: schtasks could not be started.".to_owned());
            return;
        }
    };
    let mut bytes = Vec::new();
    let read_result = child
        .stdout
        .take()
        .map(|stdout| stdout.take(OUTPUT_MAX + 1).read_to_end(&mut bytes));
    match read_result {
        Some(Ok(_)) if bytes.len() as u64 <= OUTPUT_MAX => {}
        _ => {
            let _ = child.kill();
            let _ = child.wait();
            issues.push("Scheduled tasks: XML output was unreadable or too large.".to_owned());
            return;
        }
    }
    match child.wait() {
        Ok(status) if status.success() => {}
        _ => {
            issues.push("Scheduled tasks: the query did not complete.".to_owned());
            return;
        }
    }
    let xml = String::from_utf8_lossy(&bytes);
    match parse_scheduled_tasks(xml.trim_start_matches('\u{feff}')) {
        Ok(tasks) => entries.extend(tasks),
        Err(error) => issues.push(error),
    }
}
