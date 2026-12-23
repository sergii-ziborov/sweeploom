//! Open paths grouped by folder. Pure: no egui, no I/O.

use std::collections::{BTreeMap, HashSet};
use std::path::{Path, PathBuf};

use sweeploom_procio::{OpenFile, OpenKind};

/// One open path and, for sessions, the process that holds it.
#[derive(Clone, Debug)]
pub(super) struct Item {
    pub file: OpenFile,
    pub owner: Option<String>,
    /// Completed polls in which this path was seen and total completed polls.
    pub observation: (u32, u32),
}

/// One file under a folder.
#[derive(Clone, Debug, PartialEq, Eq)]
pub(super) struct Row {
    pub name: String,
    pub path: PathBuf,
    pub read: bool,
    pub write: bool,
    pub owner: Option<String>,
    /// Completed polls in which this path was seen and total completed polls.
    pub observation: (u32, u32),
}

/// A folder that holds open files, or is itself held open.
#[derive(Clone, Debug)]
pub(super) struct Folder {
    pub path: PathBuf,
    pub label: String,
    pub held: bool,
    pub rows: Vec<Row>,
}

impl Folder {
    /// Files open for writing, read+write included.
    pub(super) fn writers(&self) -> usize {
        self.rows.iter().filter(|row| row.write).count()
    }
}

/// One visible line of the list.
pub(super) enum Line<'a> {
    Folder(&'a Folder, bool),
    File(&'a Row),
}

/// Group `items` by folder, write access first, then by file count.
/// `filter` keeps folders and files whose path contains the text.
pub(super) fn group(items: &[Item], home: &Path, filter: &str) -> Vec<Folder> {
    let mut by_dir: BTreeMap<PathBuf, Folder> = BTreeMap::new();
    for item in items {
        let file = &item.file;
        let dir = match file.kind {
            OpenKind::Dir => file.path.clone(),
            OpenKind::File => file
                .path
                .parent()
                .map_or_else(|| file.path.clone(), Path::to_path_buf),
        };
        let folder = by_dir.entry(dir.clone()).or_insert_with(|| Folder {
            label: super::facts::tilde(&dir, home),
            path: dir,
            held: false,
            rows: Vec::new(),
        });
        if file.kind == OpenKind::Dir {
            folder.held = true;
        } else {
            if let Some(row) = folder.rows.iter_mut().find(|row| row.path == file.path) {
                row.read |= file.read;
                row.write |= file.write;
                row.observation.0 = row.observation.0.max(item.observation.0);
                row.observation.1 = row.observation.1.max(item.observation.1);
                if let Some(owner) = &item.owner
                    && row
                        .owner
                        .as_ref()
                        .is_none_or(|owners| !owners.split(", ").any(|known| known == owner))
                {
                    row.owner = Some(
                        row.owner
                            .take()
                            .map_or_else(|| owner.clone(), |owners| format!("{owners}, {owner}")),
                    );
                }
            } else {
                folder.rows.push(Row {
                    name: file_name(&file.path),
                    path: file.path.clone(),
                    read: file.read,
                    write: file.write,
                    owner: item.owner.clone(),
                    observation: item.observation,
                });
            }
        }
    }
    let needle = filter.trim().to_lowercase();
    let mut folders: Vec<Folder> = by_dir
        .into_values()
        .filter_map(|folder| narrow(folder, &needle))
        .collect();
    for folder in &mut folders {
        folder.rows.sort_by(|a, b| {
            b.write
                .cmp(&a.write)
                .then_with(|| a.name.to_lowercase().cmp(&b.name.to_lowercase()))
        });
    }
    folders.sort_by(|a, b| {
        (b.writers() > 0)
            .cmp(&(a.writers() > 0))
            .then_with(|| b.rows.len().cmp(&a.rows.len()))
            .then_with(|| a.path.cmp(&b.path))
    });
    folders
}

fn narrow(mut folder: Folder, needle: &str) -> Option<Folder> {
    if needle.is_empty()
        || folder
            .path
            .to_string_lossy()
            .to_lowercase()
            .contains(needle)
    {
        return Some(folder);
    }
    folder
        .rows
        .retain(|row| row.path.to_string_lossy().to_lowercase().contains(needle));
    (!folder.rows.is_empty()).then_some(folder)
}

fn file_name(path: &Path) -> String {
    path.file_name().map_or_else(
        || path.display().to_string(),
        |name| name.to_string_lossy().into_owned(),
    )
}

/// Files and folders in the list, for the header line.
pub(super) fn totals(folders: &[Folder]) -> (usize, usize) {
    (
        folders.iter().map(|folder| folder.rows.len()).sum(),
        folders
            .iter()
            .filter(|folder| !folder.rows.is_empty())
            .count(),
    )
}

/// Lines to draw: every folder, and the files of open folders.
/// `all_open` expands everything, used while a filter is typed.
pub(super) fn flatten<'a>(
    folders: &'a [Folder],
    expanded: &HashSet<PathBuf>,
    all_open: bool,
) -> Vec<Line<'a>> {
    let mut lines = Vec::new();
    for folder in folders {
        let open = (all_open || expanded.contains(&folder.path)) && !folder.rows.is_empty();
        lines.push(Line::Folder(folder, open));
        if open {
            lines.extend(folder.rows.iter().map(Line::File));
        }
    }
    lines
}

/// "12 files", "1 file", or an empty string for a held-open directory.
pub(super) fn files_chip(count: usize) -> String {
    match count {
        0 => String::new(),
        1 => "1 file".to_owned(),
        n => format!("{n} files"),
    }
}
