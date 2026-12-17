//! Gemfile.lock. The `GEM` sections list gems from the `remote:` source or
//! sources above their `specs:`; the `GIT` and `PATH` sections are not
//! registry gems. A `GEM` section is sent only when every remote is
//! rubygems.org.

use crate::model::{Package, push};

use super::other::host_of;

const FILE: &str = "Gemfile.lock";
const PUBLIC_HOSTS: [&str; 1] = ["rubygems.org"];

#[derive(Default)]
struct Section {
    /// The section is a `GEM` section.
    gem: bool,
    remotes: Vec<String>,
    specs: Vec<(String, String)>,
}

pub(super) fn collect(text: &str, out: &mut Vec<Package>, notes: &mut Vec<String>) -> bool {
    let mut skipped = 0;
    let mut section = Section::default();
    let mut seen = false;
    for line in text.lines() {
        let line = line.trim_end();
        if line.is_empty() {
            continue;
        }
        if !line.starts_with(' ') {
            flush(std::mem::take(&mut section), out, &mut skipped);
            section.gem = line == "GEM";
            seen |= section.gem;
        } else if let Some(remote) = line.strip_prefix("  remote:") {
            section.remotes.push(remote.trim().to_owned());
        } else if let Some(spec) = line
            .strip_prefix("    ")
            .filter(|rest| !rest.starts_with(' '))
            && let Some(pair) = spec_of(spec)
        {
            section.specs.push(pair);
        }
    }
    flush(section, out, &mut skipped);
    if skipped > 0 {
        notes.push(format!(
            "{FILE} gems from a source other than rubygems.org were not sent: {skipped}."
        ));
    }
    seen || text.contains("DEPENDENCIES")
}

/// `rack (2.2.8)` as `("rack", "2.2.8")`. The platform after a `-` is dropped.
fn spec_of(spec: &str) -> Option<(String, String)> {
    let (name, rest) = spec.split_once(" (")?;
    let version = rest.strip_suffix(')')?;
    let version = version.split('-').next().unwrap_or(version);
    Some((name.trim().to_owned(), version.to_owned()))
}

fn flush(section: Section, out: &mut Vec<Package>, skipped: &mut usize) {
    if !section.gem {
        return;
    }
    let public = !section.remotes.is_empty()
        && section.remotes.iter().all(|remote| {
            remote.starts_with("https://")
                && host_of(remote).is_some_and(|host| PUBLIC_HOSTS.contains(&host.as_str()))
        });
    for (name, version) in section.specs {
        if public {
            push(out, &name, &version, "RubyGems", FILE);
        } else {
            *skipped += 1;
        }
    }
}
