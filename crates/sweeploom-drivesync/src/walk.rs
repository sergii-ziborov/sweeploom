//! Relative paths and the source walk. The walk lands with package B1.

use serde::{Deserialize, Serialize};

/// A path relative to a job root, with `/` separators and no leading slash.
#[derive(Clone, Debug, PartialEq, Eq, Hash, PartialOrd, Ord, Serialize, Deserialize)]
pub struct RelPath(pub String);

impl RelPath {
    /// The last component.
    #[must_use]
    pub fn file_name(&self) -> &str {
        self.0.rsplit('/').next().unwrap_or(&self.0)
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn the_file_name_is_the_last_component() {
        assert_eq!(RelPath("a/b/c.txt".into()).file_name(), "c.txt");
        assert_eq!(RelPath("c.txt".into()).file_name(), "c.txt");
        assert_eq!(RelPath(String::new()).file_name(), "");
    }
}
