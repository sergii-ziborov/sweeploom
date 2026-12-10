//! Exclude patterns: `*`, `?`, `**`, a trailing `/` for folders only (B.4.7).
//!
//! - A pattern without `/` matches a name at any depth; with `/` it is anchored to the job root.
//! - A folder that matches excludes everything under it.
//! - `.sweeploom-part` files and the `.sweeploom-sync` tree are always excluded.

use crate::names::is_internal;
use crate::walk::RelPath;

/// The default list for a new folder job.
pub const DEFAULT_EXCLUDES: [&str; 7] = [
    "Thumbs.db",
    "desktop.ini",
    "~$*",
    "*.tmp",
    ".DS_Store",
    "$RECYCLE.BIN/",
    "System Volume Information/",
];

/// True when any of `patterns` excludes `rel`. Case-insensitive on Windows.
#[must_use]
pub fn matches_exclude(patterns: &[String], rel: &RelPath, is_dir: bool) -> bool {
    matches_exclude_ci(patterns, rel, is_dir, cfg!(windows))
}

/// [`matches_exclude`] with the letter-case rule given.
pub(crate) fn matches_exclude_ci(
    patterns: &[String],
    rel: &RelPath,
    is_dir: bool,
    ci: bool,
) -> bool {
    let parts: Vec<&str> = rel.0.split('/').filter(|c| !c.is_empty()).collect();
    if parts.is_empty() {
        return false;
    }
    if parts.iter().any(|p| is_internal(p)) {
        return true;
    }
    if patterns.is_empty() {
        return false;
    }
    let lower: Vec<String>;
    let parts: Vec<&str> = if ci {
        lower = parts.iter().map(|p| p.to_lowercase()).collect();
        lower.iter().map(String::as_str).collect()
    } else {
        parts
    };
    patterns.iter().any(|p| one(p, &parts, is_dir, ci))
}

fn one(pattern: &str, parts: &[&str], is_dir: bool, ci: bool) -> bool {
    let pattern = pattern.trim().replace('\\', "/");
    let pattern = if ci { pattern.to_lowercase() } else { pattern };
    let (body, dir_only) = match pattern.strip_suffix('/') {
        Some(b) => (b, true),
        None => (pattern.as_str(), false),
    };
    if body.is_empty() {
        return false;
    }
    let anchored = body.contains('/');
    let pp: Vec<&str> = body.split('/').filter(|c| !c.is_empty()).collect();
    (0..parts.len()).any(|i| {
        let prefix_is_dir = i + 1 < parts.len() || is_dir;
        if dir_only && !prefix_is_dir {
            return false;
        }
        if anchored {
            match_parts(&pp, &parts[..=i])
        } else {
            glob(body, parts[i])
        }
    })
}

/// Path-aware match: `**` spans any number of components, other wildcards stay in one.
fn match_parts(pat: &[&str], text: &[&str]) -> bool {
    match pat.split_first() {
        None => text.is_empty(),
        Some((&"**", rest)) => (0..=text.len()).any(|k| match_parts(rest, &text[k..])),
        Some((p, rest)) => !text.is_empty() && glob(p, text[0]) && match_parts(rest, &text[1..]),
    }
}

/// One-name wildcard match: `*` any run (also `**`), `?` one character.
fn glob(pat: &str, text: &str) -> bool {
    let p: Vec<char> = pat.chars().collect();
    let t: Vec<char> = text.chars().collect();
    let (mut pi, mut ti) = (0, 0);
    let mut star: Option<(usize, usize)> = None;
    while ti < t.len() {
        if pi < p.len() && (p[pi] == '?' || p[pi] == t[ti]) {
            pi += 1;
            ti += 1;
        } else if pi < p.len() && p[pi] == '*' {
            star = Some((pi, ti));
            pi += 1;
        } else if let Some((sp, st)) = star {
            pi = sp + 1;
            ti = st + 1;
            star = Some((sp, st + 1));
        } else {
            return false;
        }
    }
    p[pi..].iter().all(|&c| c == '*')
}

#[cfg(test)]
mod tests {
    use super::*;

    fn pats(list: &[&str]) -> Vec<String> {
        list.iter().map(|s| (*s).to_owned()).collect()
    }

    fn m(list: &[&str], rel: &str, is_dir: bool, ci: bool) -> bool {
        matches_exclude_ci(&pats(list), &RelPath(rel.into()), is_dir, ci)
    }

    #[test]
    fn names_match_at_any_depth() {
        assert!(m(&["Thumbs.db"], "Thumbs.db", false, false));
        assert!(m(&["Thumbs.db"], "a/b/Thumbs.db", false, false));
        assert!(m(&["*.tmp"], "x/y.tmp", false, false));
        assert!(m(&["~$*"], "docs/~$report.docx", false, false));
        assert!(m(&["a?c"], "abc", false, false));
        assert!(!m(&["a?c"], "abbc", false, false));
        assert!(!m(&["*.tmp"], "y.tmpx", false, false));
    }

    #[test]
    fn a_slash_anchors_to_the_job_root() {
        assert!(m(&["build/out"], "build/out", true, false));
        assert!(m(&["build/out"], "build/out/x.o", false, false));
        assert!(!m(&["build/out"], "src/build/out", true, false));
        assert!(m(&["/top.txt"], "top.txt", false, false));
        assert!(!m(&["/top.txt"], "a/top.txt", false, false));
    }

    #[test]
    fn a_trailing_slash_means_folders_only() {
        assert!(m(&["cache/"], "cache", true, false));
        assert!(m(&["cache/"], "a/cache/file", false, false));
        assert!(!m(&["cache/"], "cache", false, false));
        assert!(!m(&["cache/"], "a/cache", false, false));
        assert!(m(&["$RECYCLE.BIN/"], "$RECYCLE.BIN/x", false, false));
    }

    #[test]
    fn double_star_spans_folders() {
        assert!(m(&["**/node_modules/"], "node_modules", true, false));
        assert!(m(
            &["**/node_modules/"],
            "a/b/node_modules/x.js",
            false,
            false
        ));
        assert!(m(&["src/**/*.bak"], "src/a/b/c.bak", false, false));
        assert!(m(&["src/**/*.bak"], "src/c.bak", false, false));
        assert!(!m(&["src/**/*.bak"], "lib/c.bak", false, false));
        assert!(m(&["**"], "anything", false, false));
    }

    #[test]
    fn letter_case_follows_the_platform_rule() {
        assert!(m(&["thumbs.DB"], "a/THUMBS.db", false, true));
        assert!(!m(&["thumbs.DB"], "a/THUMBS.db", false, false));
        assert!(m(&["Build/"], "build", true, true));
        assert_eq!(
            matches_exclude(&pats(&["X.TMP"]), &RelPath("x.tmp".into()), false),
            cfg!(windows)
        );
    }

    #[test]
    fn engine_files_are_always_excluded() {
        assert!(m(&[], ".a.txt.sweeploom-part", false, false));
        assert!(m(&[], ".sweeploom-sync/drive.json", false, false));
        assert!(!m(&[], "a.txt", false, false));
        assert!(!m(&[""], "a.txt", false, false));
        let defaults: Vec<String> = DEFAULT_EXCLUDES.iter().map(|s| (*s).to_owned()).collect();
        let rel = RelPath("System Volume Information/x".into());
        assert!(matches_exclude_ci(&defaults, &rel, false, true));
    }
}
