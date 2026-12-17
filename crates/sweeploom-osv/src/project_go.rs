//! go.sum, read only when the owner has listed private module prefixes.
//!
//! A Go module path is a repository address, so a private module's path names
//! a private repository. go.sum has no source field, so a module is sent only
//! when its path is not covered by a private prefix (GOPRIVATE style: a
//! comma-separated list of path prefixes, `*` matching within one path
//! element) and its first element looks like a public host name.

use crate::model::{Package, push};

const FILE: &str = "go.sum";

/// Split a comma, space, or line separated list of private module prefixes.
pub(super) fn patterns(list: &str) -> Vec<String> {
    list.split([',', ' ', '\t', '\r', '\n'])
        .map(str::trim)
        .filter(|pattern| !pattern.is_empty())
        .map(str::to_owned)
        .collect()
}

pub(super) fn collect(
    text: &str,
    private: &[String],
    out: &mut Vec<Package>,
    notes: &mut Vec<String>,
) -> bool {
    let mut skipped = 0;
    let mut modules = 0;
    for line in text.lines() {
        let mut parts = line.split_whitespace();
        let (Some(module), Some(version), Some(_hash)) = (parts.next(), parts.next(), parts.next())
        else {
            continue;
        };
        // `version/go.mod` lines only describe the module graph: the module's
        // code was not downloaded for this build.
        if version.ends_with("/go.mod") {
            continue;
        }
        modules += 1;
        if is_private(module, private) {
            skipped += 1;
            continue;
        }
        let version = version.trim_start_matches('v');
        let version = version.strip_suffix("+incompatible").unwrap_or(version);
        push(out, module, version, "Go", FILE);
    }
    if skipped > 0 {
        notes.push(format!(
            "{FILE} modules under a private prefix, or with no public host name, were not sent: {skipped} of {modules}."
        ));
    }
    true
}

fn is_private(module: &str, private: &[String]) -> bool {
    let first = module.split('/').next().unwrap_or_default();
    // Every public module path starts with a domain name.
    !first.contains('.')
        || private
            .iter()
            .any(|pattern| covers(pattern.trim_end_matches('/'), module))
}

/// `pattern` matches the leading path elements of `module`.
fn covers(pattern: &str, module: &str) -> bool {
    let mut wanted = pattern.split('/');
    let mut have = module.split('/');
    wanted.all(|want| have.next().is_some_and(|got| glob(want, got)))
}

/// `want` against one path element; `*` matches any run of characters and `?`
/// any one.
fn glob(want: &str, got: &str) -> bool {
    let (want, got): (Vec<char>, Vec<char>) = (want.chars().collect(), got.chars().collect());
    let (mut w, mut g) = (0, 0);
    let mut star: Option<(usize, usize)> = None;
    while g < got.len() {
        if w < want.len() && (want[w] == '?' || want[w] == got[g]) {
            w += 1;
            g += 1;
        } else if w < want.len() && want[w] == '*' {
            star = Some((w, g));
            w += 1;
        } else if let Some((star_w, star_g)) = star {
            w = star_w + 1;
            g = star_g + 1;
            star = Some((star_w, star_g + 1));
        } else {
            return false;
        }
    }
    want[w..].iter().all(|ch| *ch == '*')
}
