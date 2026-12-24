//! Startup row matching, grouping and stable sorting.

use std::cmp::Ordering;
use std::path::{Path, PathBuf};

use sweeploom_core::ProcessSnapshot;
use sweeploom_inventory::{StartupEntry, executable_path};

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
    Group(String),
    Row(Box<StartupRow>),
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
    let mut ordered = rows.to_vec();
    ordered.sort_by(|left, right| {
        let order = match sort.col {
            Col::Name => left
                .entry
                .name
                .to_lowercase()
                .cmp(&right.entry.name.to_lowercase()),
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
        if sort.desc { order.reverse() } else { order }
    });
    let mut output = Vec::new();
    let mut previous = None;
    for row in ordered {
        let title = match group {
            StartupGroup::Source => row.entry.source.label(),
            StartupGroup::Scope => row.entry.scope.label(),
        };
        if previous != Some(title) {
            output.push(StartupLine::Group(title.to_owned()));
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
