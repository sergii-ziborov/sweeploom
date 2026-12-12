//! Validation of `drive-sync.json` (B.3): on load, on save, and live in the job editor.

use std::path::Path;

use crate::config::{DriveConfig, DriveSyncConfig, LIMITS, VERSION};
use crate::names::{META_DIR, component_problem};
use crate::types::{Mode, Source};

/// Which setting a problem is about.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Field {
    /// The file version.
    Version,
    /// The drive list (count, duplicate ids).
    Drives,
    /// A drive or job id.
    Id,
    /// The drive's folder.
    RootDir,
    /// The job list of a drive.
    Jobs,
    /// A job's folder on the drive.
    Target,
    /// A job's source.
    Source,
    /// A job's mode.
    Mode,
    /// A job's exclude patterns.
    Excludes,
}

/// One validation failure, with a sentence for the UI.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Problem {
    /// The drive id, when the problem is inside a drive.
    pub drive: Option<String>,
    /// The job id, when the problem is inside a job.
    pub job: Option<String>,
    /// The setting.
    pub field: Field,
    /// What is wrong.
    pub text: String,
}

/// Check a folder name on the drive (`root_dir` or a job target): a non-empty relative path
/// with no drive or UNC prefix, `.`/`..`, `.sweeploom-sync`, reserved device name, trailing dot or
/// space, or `<>:"|?*`/control character; at most 8 components and 200 characters.
pub fn check_rel_dir(text: &str) -> Result<(), String> {
    if text.is_empty() {
        return Err("Enter a folder name.".into());
    }
    if text.chars().count() > 200 {
        return Err("The folder path is longer than 200 characters.".into());
    }
    if text.starts_with(['\\', '/']) {
        return Err("Use a folder inside the drive's sync folder, not a full path.".into());
    }
    let parts: Vec<&str> = text.split(['\\', '/']).collect();
    if parts.len() > 8 {
        return Err("Use at most 8 nested folders.".into());
    }
    for part in parts {
        if part.eq_ignore_ascii_case(META_DIR) {
            return Err(format!("{META_DIR} is reserved for SweepLoom."));
        }
        if let Some(why) = component_problem(part) {
            return Err(format!("\"{part}\" is not allowed: {why}."));
        }
    }
    Ok(())
}

/// Check a drive or job id: 1-64 of `A-Z a-z 0-9 _ -`.
pub fn check_id(id: &str) -> Result<(), String> {
    let ok = (1..=64).contains(&id.len())
        && id
            .bytes()
            .all(|b| b.is_ascii_alphanumeric() || b == b'-' || b == b'_');
    if ok {
        Ok(())
    } else {
        Err(format!("\"{id}\" is not a valid id."))
    }
}

/// True when two job targets are equal or one is a folder inside the other (letter case ignored).
#[must_use]
pub fn targets_overlap(a: &str, b: &str) -> bool {
    let split = |s: &str| -> Vec<String> { s.split(['\\', '/']).map(str::to_lowercase).collect() };
    let (a, b) = (split(a), split(b));
    a.iter().zip(&b).all(|(x, y)| x == y)
}

/// `wanted`, or `wanted (2)`, `wanted (3)` … the first that overlaps none of `taken`.
#[must_use]
pub fn unique_target(wanted: &str, taken: &[&str]) -> String {
    let free = |c: &str| !taken.iter().any(|t| targets_overlap(c, t));
    if free(wanted) {
        return wanted.to_owned();
    }
    (2..)
        .map(|n| format!("{wanted} ({n})"))
        .find(|c| free(c))
        .unwrap_or_default()
}

/// The default target of a new folder job: the source folder's name, made valid and unique.
#[must_use]
pub fn default_target(source: &Path, taken: &[&str]) -> String {
    let name = source
        .file_name()
        .map(|n| n.to_string_lossy().into_owned())
        .unwrap_or_default();
    let mut name = crate::names::sanitize(&name);
    if name == "_" || name.eq_ignore_ascii_case(META_DIR) {
        name = "Folder".into();
    }
    unique_target(&name, taken)
}

/// Every problem of the whole file.
#[must_use]
pub fn check_config(config: &DriveSyncConfig) -> Vec<Problem> {
    let mut out = Vec::new();
    let top = |field, text: String| Problem {
        drive: None,
        job: None,
        field,
        text,
    };
    if config.version != VERSION {
        out.push(top(
            Field::Version,
            format!("Unknown settings version {}.", config.version),
        ));
    }
    if config.drives.len() > LIMITS.drives {
        out.push(top(
            Field::Drives,
            format!("At most {} drives.", LIMITS.drives),
        ));
    }
    for (i, d) in config.drives.iter().enumerate() {
        if config.drives[..i].iter().any(|o| o.id == d.id) {
            out.push(top(
                Field::Drives,
                format!("Two drives share the id {}.", d.id),
            ));
        }
        out.extend(check_drive(d));
    }
    out
}

/// Every problem of one drive. A drive with problems is not run (B.3 rule 4).
#[must_use]
pub fn check_drive(d: &DriveConfig) -> Vec<Problem> {
    let mut out = Vec::new();
    let mut add = |job: Option<&str>, field, text: String| {
        out.push(Problem {
            drive: Some(d.id.clone()),
            job: job.map(str::to_owned),
            field,
            text,
        });
    };
    if let Err(e) = check_id(&d.id) {
        add(None, Field::Id, e);
    }
    if let Err(e) = check_rel_dir(&d.root_dir) {
        add(None, Field::RootDir, e);
    }
    if d.jobs.len() > LIMITS.jobs {
        add(
            None,
            Field::Jobs,
            format!("At most {} folders per drive.", LIMITS.jobs),
        );
    }
    if !d.jobs.is_empty() && d.key.serial_only {
        add(
            None,
            Field::Jobs,
            "This drive is used only as a key; SweepLoom cannot write to it.".into(),
        );
    }
    let vaults = d.jobs.iter().filter(|j| j.source == Source::Vault).count();
    if vaults > 1 {
        add(None, Field::Jobs, "Only one vault job per drive.".into());
    }
    for (i, j) in d.jobs.iter().enumerate() {
        let id = Some(j.id.as_str());
        if let Err(e) = check_id(&j.id) {
            add(id, Field::Id, e);
        }
        if d.jobs[..i].iter().any(|o| o.id == j.id) {
            add(id, Field::Id, format!("Two folders share the id {}.", j.id));
        }
        if j.excludes.len() > LIMITS.excludes {
            add(
                id,
                Field::Excludes,
                format!("At most {} exclude patterns.", LIMITS.excludes),
            );
        }
        match &j.source {
            Source::Vault => {
                if !j.target.is_empty() {
                    add(
                        id,
                        Field::Target,
                        "The vault job always writes to .sweeploom-sync.".into(),
                    );
                }
                if j.mode != Mode::Copy {
                    add(id, Field::Mode, "The vault job is never mirrored.".into());
                }
            }
            Source::Folder(p) => {
                if !p.is_absolute() {
                    add(id, Field::Source, "Choose a folder on this PC.".into());
                }
                if let Err(e) = check_rel_dir(&j.target) {
                    add(id, Field::Target, e);
                } else if let Some(o) = d.jobs[..i]
                    .iter()
                    .find(|o| o.source != Source::Vault && targets_overlap(&o.target, &j.target))
                {
                    add(
                        id,
                        Field::Target,
                        format!("\"{}\" overlaps the folder of \"{}\".", j.target, o.name),
                    );
                }
            }
        }
    }
    out
}
