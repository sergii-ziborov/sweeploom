//! CSV import from browsers and password managers. Owner: A1.
//!
//! **Stub.** The signatures are final; every function answers `Error::Bad("not built yet")`.

use std::fmt;
use std::path::Path;

use zeroize::Zeroizing;

use crate::store::Dek;
use crate::{Error, Result};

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
pub fn parse_csv(_bytes: &[u8]) -> Result<(CsvSource, Vec<ImportRow>)> {
    Err(Error::Bad("not built yet".to_owned()))
}

/// Compare rows with the vault.
pub fn classify(_folder: &Path, _dek: &Dek, _rows: &[ImportRow]) -> Result<Vec<RowStatus>> {
    Err(Error::Bad("not built yet".to_owned()))
}

/// Write the rows in one save. Returns how many items were created.
pub fn import(_folder: &Path, _dek: &Dek, _rows: Vec<ImportRow>, _now_ms: i64) -> Result<usize> {
    Err(Error::Bad("not built yet".to_owned()))
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn rows_do_not_print_passwords_and_the_stub_refuses() {
        let row = ImportRow {
            line: 2,
            title: "Site".into(),
            url: None,
            username: "me".into(),
            password: Zeroizing::new("p4ss-word".into()),
            totp: None,
            notes: Zeroizing::new(String::new()),
            tags: Vec::new(),
        };
        assert!(!format!("{row:?}").contains("p4ss"));
        assert!(parse_csv(b"name,url").is_err());
    }
}
