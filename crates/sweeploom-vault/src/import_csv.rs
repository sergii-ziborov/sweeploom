//! CSV import from browsers and password managers. Owner: A1.
//!
//! Errors name a line number and a column at most, never a value.

use std::fmt;
use std::path::Path;

use zeroize::Zeroizing;

use crate::items::{Category, FieldKind};
use crate::items_ops::util::{self, host_of};
use crate::store::body_v2::{Entry, blank, field};
use crate::store::{self, Dek};
use crate::{Error, Result};

#[path = "import_parse.rs"]
mod parse;

/// Which export a file looks like, from its header row.
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum CsvSource {
    /// Chrome or Edge.
    Chrome,
    /// Firefox.
    Firefox,
    /// Bitwarden.
    Bitwarden,
    /// 1Password CSV.
    OnePassword,
    /// Anything else, with the columns the person picked.
    Generic(ColumnMap),
}

/// Zero-based column numbers of a generic file. `None` means the column is absent.
#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct ColumnMap {
    /// Title column.
    pub title: Option<usize>,
    /// Website column.
    pub url: Option<usize>,
    /// Username column.
    pub username: Option<usize>,
    /// Password column.
    pub password: Option<usize>,
}

/// One row of an import.
pub struct ImportRow {
    /// Line number in the file, for error messages.
    pub line: usize,
    /// Title.
    pub title: String,
    /// Website.
    pub url: Option<String>,
    /// Username.
    pub username: String,
    /// Password.
    pub password: Zeroizing<String>,
    /// One-time code seed.
    pub totp: Option<Zeroizing<String>>,
    /// Notes.
    pub notes: Zeroizing<String>,
    /// Tags.
    pub tags: Vec<String>,
}

impl fmt::Debug for ImportRow {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.debug_struct("ImportRow")
            .field("line", &self.line)
            .field("title", &self.title)
            .finish_non_exhaustive()
    }
}

/// What an import will do with a row.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum RowStatus {
    /// A new login.
    New,
    /// Same website, username and password: skipped.
    Duplicate,
    /// Same website and username, different password: imported and tagged.
    PasswordDiffers,
    /// Unusable, with the reason.
    Invalid(&'static str),
}

/// Detect the source and parse the rows. At most 20 MB and 10,000 rows.
pub fn parse_csv(bytes: &[u8]) -> Result<(CsvSource, Vec<ImportRow>)> {
    if bytes.len() > parse::MAX_BYTES {
        return Err(Error::Bad("the file is larger than 20 MB".to_owned()));
    }
    let bytes = bytes.strip_prefix(b"\xEF\xBB\xBF").unwrap_or(bytes);
    let text = std::str::from_utf8(bytes)
        .map_err(|_| Error::Bad("the file is not UTF-8 text".to_owned()))?;
    let records = parse::records(text)?;
    let Some((header, rows)) = records.split_first() else {
        return Err(Error::Bad("the file is empty".to_owned()));
    };
    if rows.len() > parse::MAX_ROWS {
        return Err(parse::too_many());
    }
    let (source, columns) = parse::detect(&header.cells);
    Ok((
        source,
        rows.iter()
            .map(|record| parse::row(record, &columns))
            .collect(),
    ))
}

/// Compare rows with the vault (and with earlier rows of the same file).
pub fn classify(folder: &Path, dek: &Dek, rows: &[ImportRow]) -> Result<Vec<RowStatus>> {
    Ok(statuses(&store::load(folder, dek)?, rows))
}

/// Write the New and PasswordDiffers rows in one save. Returns how many items were created.
pub fn import(folder: &Path, dek: &Dek, rows: Vec<ImportRow>, now_ms: i64) -> Result<usize> {
    let mut made = 0;
    store::mutate(folder, dek, |entries| {
        let found = statuses(entries, &rows);
        for (row, status) in rows.iter().zip(found) {
            let conflict = match status {
                RowStatus::New => false,
                RowStatus::PasswordDiffers => true,
                RowStatus::Duplicate | RowStatus::Invalid(_) => continue,
            };
            let entry = entry_of(entries, row, conflict, now_ms);
            entries.push(entry);
            made += 1;
        }
        Ok(())
    })?;
    Ok(made)
}

/// `(host, username)` and the password of every live login.
type Known = Vec<(String, String, Zeroizing<String>)>;

fn statuses(entries: &[Entry], rows: &[ImportRow]) -> Vec<RowStatus> {
    let mut known: Known = Vec::new();
    for entry in entries {
        let item = &entry.item;
        if item.category != Category::Login || item.trashed_ms.is_some() {
            continue;
        }
        let user = util::value(item, "username").unwrap_or_default().to_owned();
        let password = Zeroizing::new(util::value(item, "password").unwrap_or_default().to_owned());
        let mut hosts: Vec<String> = item
            .fields
            .iter()
            .filter(|one| one.kind == FieldKind::Url)
            .map(|one| host_of(&one.value))
            .collect();
        if hosts.is_empty() {
            hosts.push(String::new());
        }
        for host in hosts {
            known.push((host, user.clone(), password.clone()));
        }
    }
    rows.iter()
        .map(|row| {
            if let Some(reason) = invalid(row) {
                return RowStatus::Invalid(reason);
            }
            let host = row.url.as_deref().map(host_of).unwrap_or_default();
            let same = known
                .iter()
                .filter(|(seen, user, _)| *seen == host && *user == row.username);
            let mut status = RowStatus::New;
            for (_, _, password) in same {
                if *password == row.password {
                    return RowStatus::Duplicate;
                }
                status = RowStatus::PasswordDiffers;
            }
            known.push((host, row.username.clone(), row.password.clone()));
            status
        })
        .collect()
}

fn invalid(row: &ImportRow) -> Option<&'static str> {
    if row.password.is_empty() {
        Some("no password")
    } else if row.title.trim().is_empty() {
        Some("no title or website")
    } else if row.password.len() > 4096 || row.username.len() > 4096 || row.notes.len() > 65_536 {
        Some("a value is too long")
    } else if row
        .totp
        .as_ref()
        .is_some_and(|seed| crate::totp::parse_totp(seed).is_err())
    {
        Some("the one-time code is not valid")
    } else {
        None
    }
}

fn entry_of(entries: &[Entry], row: &ImportRow, conflict: bool, now_ms: i64) -> Entry {
    let name = util::unique_name(entries, &row.title);
    let mut item = blank(&name, &row.title, Category::Login, now_ms);
    item.fields.push(field(
        "username",
        "Username",
        FieldKind::Text,
        &row.username,
    ));
    item.fields.push(field(
        "password",
        "Password",
        FieldKind::Secret,
        &row.password,
    ));
    if let Some(url) = &row.url {
        item.fields
            .push(field("url", "Website", FieldKind::Url, url));
    }
    if let Some(seed) = &row.totp {
        item.fields
            .push(field("totp", "One-time code", FieldKind::Totp, seed));
    }
    item.notes = row.notes.clone();
    let mut tags = row.tags.clone();
    tags.push("imported".to_owned());
    if conflict {
        tags.push("imported-conflict".to_owned());
    }
    tags.dedup();
    item.tags = tags;
    Entry {
        item,
        passkey: None,
    }
}

#[cfg(test)]
#[path = "import_tests.rs"]
mod tests;
