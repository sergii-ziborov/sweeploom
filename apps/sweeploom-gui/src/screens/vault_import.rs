//! CSV import (A.1): pick a file (drop it on the window or type its path), read it on a worker,
//! preview every row with its status, then write all new items in one call. The preview shows
//! titles, usernames and hosts only; it counts as a secret on screen like a revealed field.

use std::path::{Path, PathBuf};

use sweeploom_vault::{ImportRow, RowStatus};

/// The preview: where the rows came from and what each would do.
struct Parsed {
    label: &'static str,
    rows: Vec<ImportRow>,
    statuses: Vec<RowStatus>,
}

/// Import state: the path box, the preview and the file for the Recycle Bin offer.
#[derive(Default)]
pub(crate) struct Import {
    asking: bool,
    path: String,
    parsing: bool,
    running: bool,
    parsed: Option<Parsed>,
    error: Option<String>,
    file: Option<PathBuf>,
}

/// How many rows each status has.
#[derive(Debug, Default, PartialEq, Eq)]
pub(crate) struct Totals {
    pub new: usize,
    pub duplicate: usize,
    pub differs: usize,
    pub invalid: usize,
}

/// Count the statuses.
#[must_use]
pub(crate) fn totals(statuses: &[RowStatus]) -> Totals {
    let mut out = Totals::default();
    for status in statuses {
        match status {
            RowStatus::New => out.new += 1,
            RowStatus::Duplicate => out.duplicate += 1,
            RowStatus::PasswordDiffers => out.differs += 1,
            RowStatus::Invalid(_) => out.invalid += 1,
        }
    }
    out
}

/// The host of a website, for the preview column.
#[must_use]
pub(crate) fn host_of(url: &str) -> String {
    let rest = url.split_once("://").map_or(url, |(_, rest)| rest);
    let end = rest.find(['/', '?', '#']).unwrap_or(rest.len());
    let host = rest[..end].rsplit('@').next().unwrap_or("");
    host.split(':')
        .next()
        .unwrap_or("")
        .trim_start_matches("www.")
        .to_owned()
}

/// A dropped file that looks like a CSV export.
#[must_use]
pub(crate) fn is_csv(path: &Path) -> bool {
    path.extension()
        .and_then(|ext| ext.to_str())
        .is_some_and(|ext| ext.eq_ignore_ascii_case("csv"))
}

impl Import {
    /// Ask for a file.
    pub(crate) fn open_dialog(&mut self) {
        self.asking = true;
        self.error = None;
    }

    /// A dialog or the preview is open.
    pub(crate) fn is_open(&self) -> bool {
        self.asking || self.parsed.is_some()
    }

    /// The preview counts as a secret on screen.
    pub(crate) fn shown(&self) -> usize {
        usize::from(self.parsed.is_some())
    }

    /// Close everything and forget the rows.
    pub(crate) fn close(&mut self) {
        *self = Self {
            file: self.file.take(),
            ..Self::default()
        };
    }

    /// The worker read and classified the file.
    pub(crate) fn parsed(
        &mut self,
        label: &'static str,
        rows: Vec<ImportRow>,
        statuses: Vec<RowStatus>,
    ) {
        self.parsing = false;
        self.asking = false;
        self.parsed = Some(Parsed {
            label,
            rows,
            statuses,
        });
    }

    /// The worker failed.
    pub(crate) fn failed(&mut self, text: String) {
        self.parsing = false;
        self.running = false;
        self.error = Some(text);
    }

    /// The rows were written.
    pub(crate) fn finished(&mut self, _count: usize) {
        self.running = false;
        self.parsed = None;
        self.asking = false;
    }

    /// The file that was read last.
    pub(crate) fn file(&self) -> Option<&Path> {
        self.file.as_deref()
    }

    /// Move the CSV file to the Recycle Bin. Returns the sentence to show.
    pub(crate) fn trash_file(&mut self, home: &Path) -> String {
        let Some(path) = self.file.take() else {
            return "The file is gone.".to_owned();
        };
        let bin = crate::os_words::trash_name();
        let result = sweeploom_exec::prepare_trash(&path, home).and_then(|target| {
            let (done, errors) = if crate::edition::STORE {
                sweeploom_exec::apply_trash_using(
                    &[target],
                    home,
                    &[],
                    crate::edition::bridge::trash,
                )
            } else {
                sweeploom_exec::apply_trash_with(&[target], home, &[])
            };
            if done.is_empty() {
                Err(errors.join(" "))
            } else {
                Ok(())
            }
        });
        match result {
            Ok(()) => format!("Moved the CSV file to the {bin}."),
            Err(_) => format!("The CSV file could not be moved to the {bin}. Delete it yourself."),
        }
    }

    fn importable(&self) -> usize {
        self.parsed.as_ref().map_or(0, |parsed| {
            let totals = totals(&parsed.statuses);
            totals.new + totals.differs
        })
    }
}

#[path = "vault_import_ui.rs"]
mod ui;

pub(super) use ui::draw;

#[cfg(test)]
#[path = "vault_import_tests.rs"]
mod tests;
