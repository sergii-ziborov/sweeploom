//! Startup row matching, grouping and stable sorting.

use std::cmp::Ordering;
use std::path::{Path, PathBuf};

use sweeploom_core::ProcessSnapshot;
use sweeploom_inventory::{StartupEntry, StartupSource, executable_path};

use crate::sort::{Col, Sort};

#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub(crate) enum StartupGroup {
    #[default]
    Source,
    Scope,
}

#[derive(Clone, Debug)]
pub(crate) struct StartupRow {
    pub(crate) entry: StartupEntry,
    pub(crate) process: Option<ProcessSnapshot>,
    pub(crate) command: String,
    pub(crate) executable: Option<PathBuf>,
}

#[derive(Clone, Debug)]
pub(crate) enum StartupLine {
    Group {
        title: String,
        count: usize,
        running: usize,
    },
    Row(Box<StartupRow>),
}

pub(crate) fn display_name(entry: &StartupEntry) -> String {
    let name = entry.name.rsplit(['\\', '/']).next().unwrap_or(&entry.name);
    let name = name.split_once('{').map_or(name, |(head, _)| head);
    let mut name = name.trim_end_matches(['-', '_', ':', ' ']).to_owned();
    if entry.source == StartupSource::ScheduledTask {
        name = without_numeric_version(&name);
        name = name.strip_suffix("TaskUser").unwrap_or(&name).to_owned();
    }
    if is_reverse_dns(&name) {
        name = name.rsplit('.').next().unwrap_or(&name).to_owned();
    }
    let name = humanize(&name);
    if name.is_empty() { entry.name.clone() } else { name }
}

pub(crate) fn subtitle(row: &StartupRow) -> String {
    row.entry
        .description
        .as_deref()
        .map(str::trim)
        .filter(|text| !text.is_empty() && !text.starts_with("Starts from "))
        .map(str::to_owned)
        .or_else(|| {
            row.executable
                .as_ref()
                .and_then(|path| path.file_name())
                .map(|name| name.to_string_lossy().into_owned())
        })
        .or_else(|| {
            row.entry
                .path
                .as_ref()
                .map(|path| crate::format::short_path(path))
        })
        .unwrap_or_else(|| row.entry.source.label().to_owned())
}

pub(crate) fn secondary_label(group: StartupGroup) -> &'static str {
    match group {
        StartupGroup::Source => "Scope",
        StartupGroup::Scope => "Source",
    }
}

fn without_numeric_version(name: &str) -> String {
    let parts: Vec<_> = name.split('.').collect();
    let Some(first) = parts
        .iter()
        .enumerate()
        .skip(1)
        .position(|(_, part)| !part.is_empty() && part.bytes().all(|byte| byte.is_ascii_digit()))
        .map(|index| index + 1)
    else {
        return name.to_owned();
    };
    if parts.len() - first < 2
        || !parts[first..]
            .iter()
            .all(|part| !part.is_empty() && part.bytes().all(|byte| byte.is_ascii_digit()))
    {
        return name.to_owned();
    }
    let mut base = parts[..first].join(".");
    let trimmed = base.trim_end_matches(|ch: char| ch.is_ascii_digit()).len();
    base.truncate(trimmed);
    base
}

fn is_reverse_dns(name: &str) -> bool {
    let parts: Vec<_> = name.split('.').collect();
    parts.len() >= 3
        && parts.iter().all(|part| {
            !part.is_empty()
                && part
                    .bytes()
                    .all(|byte| byte.is_ascii_lowercase() || byte.is_ascii_digit())
        })
}

fn humanize(name: &str) -> String {
    if name.chars().any(char::is_whitespace) {
        return name.split_whitespace().collect::<Vec<_>>().join(" ");
    }
    let chars: Vec<_> = name.chars().collect();
    let mut output = String::with_capacity(name.len() + 8);
    for (index, ch) in chars.iter().copied().enumerate() {
        let previous = index.checked_sub(1).and_then(|i| chars.get(i)).copied();
        let next = chars.get(index + 1).copied();
        let boundary = index > 0
            && ch.is_uppercase()
            && (previous.is_some_and(|prev| prev.is_lowercase() || prev.is_ascii_digit())
                || (previous.is_some_and(char::is_uppercase)
                    && next.is_some_and(char::is_lowercase)));
        if boundary || (ch == '_' && !output.ends_with(' ')) {
            output.push(' ');
        }
        if ch != '_' {
            output.push(ch);
        }
    }
    if output.chars().next().is_some_and(|ch| ch.is_ascii_lowercase()) {
        output.replace_range(..1, &output[..1].to_uppercase());
    }
    output.trim().to_owned()
}

pub(crate) fn collect(entries: &[StartupEntry], processes: &[ProcessSnapshot]) -> Vec<StartupRow> {
    entries
        .iter()
        .map(|entry| {
            let executable = entry
                .command
                .as_deref()
                .and_then(executable_path)
                .or_else(|| entry.path.clone().filter(|path| is_absolute(path)));
            let process = executable.as_ref().and_then(|wanted| {
                processes
                    .iter()
                    .find(|process| {
                        process.exe.as_ref().is_some_and(|exe| {
                            is_absolute(exe) && normalized(exe) == normalized(wanted)
                        })
                    })
                    .cloned()
            });
            StartupRow {
                entry: entry.clone(),
                process,
                command: entry.command.as_deref().map_or_else(
                    || {
                        entry
                            .path
                            .as_ref()
                            .map_or_else(String::new, |path| crate::format::short_path(path))
                    },
                    crate::watch::redact::command,
                ),
                executable,
            }
        })
        .collect()
}

pub(crate) fn lines(rows: &[StartupRow], group: StartupGroup, sort: Sort) -> Vec<StartupLine> {
    let group_of = |row: &StartupRow| match group {
        StartupGroup::Source => row.entry.source.label(),
        StartupGroup::Scope => row.entry.scope.label(),
    };
    let mut ordered = rows.to_vec();
    ordered.sort_by(|left, right| {
        let group_order = group_of(left).cmp(group_of(right));
        let order = match sort.col {
            Col::Name => display_name(&left.entry)
                .to_lowercase()
                .cmp(&display_name(&right.entry).to_lowercase()),
            Col::Size => metric(left, |process| process.rss_bytes)
                .cmp(&metric(right, |process| process.rss_bytes)),
            Col::Cpu => metric(left, |process| process.cpu_percent)
                .total_cmp(&metric(right, |process| process.cpu_percent)),
            Col::Status => left.process.is_some().cmp(&right.process.is_some()),
            Col::Pid => left
                .process
                .as_ref()
                .map_or(0, |process| process.pid)
                .cmp(&right.process.as_ref().map_or(0, |process| process.pid)),
            _ => Ordering::Equal,
        };
        let order = if sort.desc { order.reverse() } else { order };
        group_order.then(order)
    });
    let mut output = Vec::new();
    let mut previous = None;
    for row in ordered.iter().cloned() {
        let title = group_of(&row);
        if previous != Some(title) {
            let in_group: Vec<_> = ordered
                .iter()
                .filter(|other| group_of(other) == title)
                .collect();
            output.push(StartupLine::Group {
                title: title.to_owned(),
                count: in_group.len(),
                running: in_group
                    .iter()
                    .filter(|row| row.process.is_some())
                    .count(),
            });
            previous = Some(title);
        }
        output.push(StartupLine::Row(Box::new(row)));
    }
    output
}

fn metric<T>(row: &StartupRow, read: impl FnOnce(&ProcessSnapshot) -> T) -> T
where
    T: Default,
{
    row.process.as_ref().map(read).unwrap_or_default()
}

fn is_absolute(path: &Path) -> bool {
    path.is_absolute() || (cfg!(windows) && path.to_string_lossy().as_bytes().get(1) == Some(&b':'))
}

fn normalized(path: &Path) -> String {
    let path = crate::format::plain_text(&path.to_string_lossy());
    if cfg!(windows) {
        path.replace('/', "\\")
            .trim_end_matches('\\')
            .to_lowercase()
    } else {
        path
    }
}

#[cfg(test)]
#[path = "startup_tests.rs"]
mod tests;
