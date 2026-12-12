//! The path rules behind `ease::classify`. Owner: D3.
//!
//! A path is split into lowercase components. A rule row names a base (the volume root, the
//! home folder, the end of the path, or just the folder name), the components after that base,
//! the class and the reason shown on hover. `*` stands for one component, and a trailing `*`
//! for a prefix (`onedrive*`). A row matches the folder it names, not what is below it: the
//! children inherit the verdict from their parent, unless they match something themselves.

use std::path::Path;

use crate::ease::EaseContext;
use crate::model_more::SpaceClass;
use crate::model_volume::Platform;

#[path = "ease_tables.rs"]
mod tables;

/// What the components of a rule row are counted from.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(crate) enum Base {
    /// The volume root (`C:\` on Windows, `/` elsewhere).
    Volume,
    /// The user's home folder.
    Home,
    /// The end of the path, at any depth.
    Tail,
    /// The name of the last component, at any depth.
    Name,
}

/// One row of a rule table.
#[derive(Clone, Copy, Debug)]
pub(crate) struct Row {
    pub(crate) base: Base,
    pub(crate) path: &'static [&'static str],
    pub(crate) class: SpaceClass,
    pub(crate) reason: &'static str,
}

/// A path split for matching.
pub struct Parts {
    platform: Platform,
    all: Vec<String>,
    /// Index of the first component below the volume root.
    below_root: usize,
    /// Index of the first component below the home folder, when the path is inside it.
    below_home: Option<usize>,
    /// The path is the temp folder.
    is_temp: bool,
}

/// Lowercase components of `path`, splitting on both separators.
pub(crate) fn components(path: &Path) -> Vec<String> {
    let text = path.to_string_lossy();
    let text = text.strip_prefix("\\\\?\\").unwrap_or(&text);
    text.split(['/', '\\'])
        .filter(|part| !part.is_empty() && *part != ".")
        .map(str::to_lowercase)
        .collect()
}

impl Parts {
    /// Split `path` against the folders of `ctx`.
    #[must_use]
    pub fn new(ctx: &EaseContext, path: &Path) -> Self {
        let all = components(path);
        let drive = |part: &String| part.ends_with(':') || part.starts_with("volume{");
        let below_root =
            usize::from(ctx.platform == Platform::Windows && all.first().is_some_and(drive));
        let home = components(&ctx.home);
        let below_home = (!home.is_empty() && all.starts_with(&home) && all.len() >= home.len())
            .then_some(home.len());
        let temp = components(&ctx.temp);
        let is_temp = !temp.is_empty() && temp == all;
        Self {
            platform: ctx.platform,
            all,
            below_root,
            below_home,
            is_temp,
        }
    }

    fn rest(&self, base: Base) -> Option<&[String]> {
        match base {
            Base::Volume => self.all.get(self.below_root..),
            Base::Home => self.below_home.and_then(|at| self.all.get(at..)),
            Base::Tail | Base::Name => Some(&self.all),
        }
    }
}

/// One component against a pattern: `*`, a prefix with a trailing `*`, or an exact name.
fn glob(pattern: &str, part: &str) -> bool {
    match pattern.strip_suffix('*') {
        Some("") => true,
        Some(prefix) => part.starts_with(prefix),
        None => pattern == part,
    }
}

fn same(pattern: &[&str], parts: &[String]) -> bool {
    pattern.len() == parts.len() && pattern.iter().zip(parts).all(|(p, c)| glob(p, c))
}

/// The row matches the folder itself.
fn row_matches(row: &Row, parts: &Parts) -> bool {
    let Some(rest) = parts.rest(row.base) else {
        return false;
    };
    match row.base {
        Base::Volume | Base::Home => same(row.path, rest),
        Base::Tail => {
            rest.len() >= row.path.len() && same(row.path, &rest[rest.len() - row.path.len()..])
        }
        Base::Name => rest.last().is_some_and(|name| glob(row.path[0], name)),
    }
}

/// The path is `pattern` or inside it.
fn inside(pattern: &[&str], parts: &Parts) -> bool {
    let Some(rest) = parts.rest(Base::Volume) else {
        return false;
    };
    rest.len() >= pattern.len() && same(pattern, &rest[..pattern.len()])
}

/// Reason a path can never be touched, when it is system data (step 1 of the order).
#[must_use]
pub fn hard_keep(parts: &Parts) -> Option<&'static str> {
    tables::hard(parts.platform)
        .iter()
        .find(|(pattern, _)| inside(pattern, parts))
        .map(|(_, reason)| *reason)
}

/// Class and reason of the first rule that matches (step 3 of the order).
#[must_use]
pub fn rule_for(parts: &Parts) -> Option<(SpaceClass, &'static str)> {
    if parts.is_temp {
        return Some((SpaceClass::Easy, "Temporary files."));
    }
    tables::rows(parts.platform)
        .iter()
        .chain(tables::COMMON)
        .find(|row| row_matches(row, parts))
        .map(|row| (row.class, row.reason))
}
