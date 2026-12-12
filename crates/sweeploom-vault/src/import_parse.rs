//! RFC 4180 CSV reading and the header → source mapping. Errors name a line and a
//! column, never a value.

use zeroize::Zeroizing;

use super::{ColumnMap, CsvSource, ImportRow};
use crate::items_ops::util::host_of;
use crate::{Error, Result};

pub(super) const MAX_BYTES: usize = 20 * 1024 * 1024;
pub(super) const MAX_ROWS: usize = 10_000;

/// One record: the line it starts on and its cells. Cells are wiped on drop.
pub(super) struct Record {
    pub(super) line: usize,
    pub(super) cells: Vec<Zeroizing<String>>,
}

/// Split text into records. Quoted cells may hold commas, quotes (`""`) and newlines.
pub(super) fn records(text: &str) -> Result<Vec<Record>> {
    let mut out = Vec::new();
    let mut cells: Vec<Zeroizing<String>> = Vec::new();
    let mut cell = Zeroizing::new(String::new());
    let (mut line, mut start, mut quoted, mut was_quoted) = (1, 1, false, false);
    let mut chars = text.chars().peekable();
    while let Some(ch) = chars.next() {
        if quoted {
            match ch {
                '"' if chars.peek() == Some(&'"') => {
                    chars.next();
                    cell.push('"');
                }
                '"' => quoted = false,
                '\n' => {
                    line += 1;
                    cell.push('\n');
                }
                _ => cell.push(ch),
            }
            continue;
        }
        match ch {
            '"' if cell.is_empty() && !was_quoted => {
                quoted = true;
                was_quoted = true;
            }
            ',' => {
                cells.push(std::mem::replace(&mut cell, Zeroizing::new(String::new())));
                was_quoted = false;
            }
            '\r' if chars.peek() == Some(&'\n') => {}
            '\n' | '\r' => {
                cells.push(std::mem::replace(&mut cell, Zeroizing::new(String::new())));
                push_record(&mut out, start, std::mem::take(&mut cells));
                was_quoted = false;
                line += 1;
                start = line;
            }
            _ => cell.push(ch),
        }
        if out.len() > MAX_ROWS + 1 {
            return Err(too_many());
        }
    }
    if quoted {
        return Err(Error::Bad(format!(
            "line {start}: a quoted value is not closed"
        )));
    }
    if !cell.is_empty() || !cells.is_empty() {
        cells.push(cell);
        push_record(&mut out, start, cells);
    }
    if out.len() > MAX_ROWS + 1 {
        return Err(too_many());
    }
    Ok(out)
}

pub(super) fn too_many() -> Error {
    Error::Bad(format!("the file has more than {MAX_ROWS} rows"))
}

fn push_record(out: &mut Vec<Record>, line: usize, cells: Vec<Zeroizing<String>>) {
    if cells.iter().any(|cell| !cell.trim().is_empty()) {
        out.push(Record { line, cells });
    }
}

/// Column numbers of one source.
#[derive(Default)]
pub(super) struct Columns {
    pub(super) title: Option<usize>,
    pub(super) url: Option<usize>,
    pub(super) username: Option<usize>,
    pub(super) password: Option<usize>,
    pub(super) totp: Option<usize>,
    pub(super) notes: Option<usize>,
    pub(super) tags: Option<usize>,
    pub(super) folder: Option<usize>,
}

/// Detect the source from the header row and find its columns.
pub(super) fn detect(header: &[Zeroizing<String>]) -> (CsvSource, Columns) {
    let names: Vec<String> = header
        .iter()
        .map(|cell| cell.trim().trim_start_matches('\u{feff}').to_lowercase())
        .collect();
    let col = |options: &[&str]| {
        options
            .iter()
            .find_map(|wanted| names.iter().position(|name| name == wanted))
    };
    let has = |name: &str| names.iter().any(|seen| seen == name);
    let mut columns = Columns {
        notes: col(&["notes", "note", "comments"]),
        ..Columns::default()
    };
    let source = if has("login_uri") && has("login_password") {
        columns.title = col(&["name"]);
        columns.url = col(&["login_uri"]);
        columns.username = col(&["login_username"]);
        columns.password = col(&["login_password"]);
        columns.totp = col(&["login_totp"]);
        columns.folder = col(&["folder"]);
        CsvSource::Bitwarden
    } else if has("title") && has("password") && has("username") {
        columns.title = col(&["title"]);
        columns.url = col(&["url", "website", "urls"]);
        columns.username = col(&["username"]);
        columns.password = col(&["password"]);
        columns.totp = col(&["otpauth", "one-time password", "one time password"]);
        columns.tags = col(&["tags"]);
        CsvSource::OnePassword
    } else if has("name") && has("url") && has("username") && has("password") {
        columns.title = col(&["name"]);
        columns.url = col(&["url"]);
        columns.username = col(&["username"]);
        columns.password = col(&["password"]);
        CsvSource::Chrome
    } else if has("url") && has("username") && has("password") && !has("name") {
        columns.url = col(&["url"]);
        columns.username = col(&["username"]);
        columns.password = col(&["password"]);
        CsvSource::Firefox
    } else {
        let map = ColumnMap {
            title: col(&["title", "name", "account", "site"]),
            url: col(&["url", "website", "uri", "login_uri", "address"]),
            username: col(&["username", "user", "login", "email", "user name"]),
            password: col(&["password", "pass", "pwd", "secret"]),
        };
        columns.title = map.title;
        columns.url = map.url;
        columns.username = map.username;
        columns.password = map.password;
        CsvSource::Generic(map)
    };
    (source, columns)
}

/// One record → one import row.
pub(super) fn row(record: &Record, columns: &Columns) -> ImportRow {
    let cell = |at: Option<usize>| -> &str {
        at.and_then(|at| record.cells.get(at))
            .map_or("", |cell| cell.trim())
    };
    let url = Some(cell(columns.url).to_owned()).filter(|url| !url.is_empty());
    let mut title = cell(columns.title).to_owned();
    if title.is_empty() {
        title = url.as_deref().map(host_of).unwrap_or_default();
    }
    let mut tags: Vec<String> = cell(columns.tags)
        .split([',', ';'])
        .map(str::trim)
        .filter(|tag| !tag.is_empty())
        .map(|tag| tag.chars().take(32).collect())
        .collect();
    let folder = cell(columns.folder);
    if !folder.is_empty() {
        tags.push(folder.chars().take(32).collect());
    }
    tags.truncate(14);
    let totp = cell(columns.totp);
    ImportRow {
        line: record.line,
        title: title.chars().take(200).collect(),
        url,
        username: cell(columns.username).to_owned(),
        password: Zeroizing::new(
            columns
                .password
                .and_then(|at| record.cells.get(at))
                .map_or_else(String::new, |cell| cell.to_string()),
        ),
        totp: (!totp.is_empty()).then(|| Zeroizing::new(totp.to_owned())),
        notes: Zeroizing::new(cell(columns.notes).to_owned()),
        tags,
    }
}
