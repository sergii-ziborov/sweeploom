//! File names: what Windows file systems refuse, and the engine's own names.

/// The hidden folder on the drive that holds manifests, archives and vault copies.
pub(crate) const META_DIR: &str = ".sweeploom-sync";
/// Suffix of a file that is still being written.
pub(crate) const PART_SUFFIX: &str = ".sweeploom-part";
/// Suffix of the temporary name used by a case-only rename.
pub(crate) const CASE_SUFFIX: &str = ".sweeploom-case";

const RESERVED: [&str; 4] = ["con", "prn", "aux", "nul"];

/// True for names the engine writes itself; they are never synced or deleted as user files.
pub(crate) fn is_internal(name: &str) -> bool {
    name.eq_ignore_ascii_case(META_DIR)
        || name.ends_with(PART_SUFFIX)
        || name.ends_with(CASE_SUFFIX)
}

/// True for a vault file's name: `vault.slv*.json` (the vault, its backups, its drive copies) and
/// `vault.slv*.tmp` (its write temporaries), in any letter case. Folder jobs never copy these:
/// such a file can hold Windows Hello slots, and only the Vault job writes a copy without them.
pub(crate) fn is_vault_name(name: &str) -> bool {
    let lower = name.to_ascii_lowercase();
    lower.starts_with("vault.slv") && (lower.ends_with(".json") || lower.ends_with(".tmp"))
}

/// The vault folder's write lock, `vault.slv.lock`.
pub(crate) const VAULT_LOCK: &str = "vault.slv.lock";

/// True for the vault's write lock in any letter case. Folder jobs never copy it and never
/// compare, delete or archive one on the drive: a copied lock made a job folder look like a live
/// vault to the arrival strip.
pub(crate) fn is_vault_lock(name: &str) -> bool {
    name.eq_ignore_ascii_case(VAULT_LOCK)
}

/// True for `CON`, `PRN`, `AUX`, `NUL`, `COM1-9`, `LPT1-9`, with or without an extension.
pub(crate) fn is_reserved(name: &str) -> bool {
    let stem = name.split('.').next().unwrap_or(name).trim_end();
    let lower = stem.to_ascii_lowercase();
    if RESERVED.contains(&lower.as_str()) {
        return true;
    }
    let b = lower.as_bytes();
    b.len() == 4
        && (lower.starts_with("com") || lower.starts_with("lpt"))
        && (b'1'..=b'9').contains(&b[3])
}

/// Why one path component cannot exist on a Windows file system, or `None` when it can.
pub(crate) fn component_problem(name: &str) -> Option<&'static str> {
    if name.is_empty() {
        return Some("an empty name");
    }
    if name == "." || name == ".." {
        return Some("`.` or `..`");
    }
    if name
        .chars()
        .any(|c| "<>:\"|?*\\/".contains(c) || c.is_control())
    {
        return Some("a character Windows does not allow (<>:\"|?* or a control character)");
    }
    if name.ends_with('.') || name.ends_with(' ') {
        return Some("a name ending in a dot or a space");
    }
    if is_reserved(name) {
        return Some("a reserved device name such as CON or AUX");
    }
    None
}

/// A name safe to use as one folder component (archive folders named after jobs).
pub(crate) fn sanitize(name: &str) -> String {
    let mut out: String = name
        .chars()
        .map(|c| {
            if "<>:\"|?*\\/".contains(c) || c.is_control() {
                '_'
            } else {
                c
            }
        })
        .collect();
    while out.ends_with('.') || out.ends_with(' ') {
        out.pop();
    }
    if out.is_empty() || is_reserved(&out) || out == "." || out == ".." {
        out.insert(0, '_');
    }
    out
}

/// `.name.sweeploom-part` for `name`.
pub(crate) fn part_name(name: &str) -> String {
    format!(".{name}{PART_SUFFIX}")
}

/// The final name a part file belongs to.
pub(crate) fn part_target(part: &str) -> Option<&str> {
    part.strip_prefix('.')?
        .strip_suffix(PART_SUFFIX)
        .filter(|n| !n.is_empty())
}

/// `.name.sweeploom-case` for `name`.
pub(crate) fn case_name(name: &str) -> String {
    format!(".{name}{CASE_SUFFIX}")
}

/// The final name a case-rename temporary belongs to.
pub(crate) fn case_target(tmp: &str) -> Option<&str> {
    tmp.strip_prefix('.')?
        .strip_suffix(CASE_SUFFIX)
        .filter(|n| !n.is_empty())
}

/// `name (drive copy 2026-12-10 1402).ext`, with ` 2`, ` 3` … after the time when `n > 1`.
pub(crate) fn drive_copy_name(name: &str, stamp: &str, n: usize) -> String {
    let (stem, ext) = match name.rfind('.') {
        Some(i) if i > 0 => (&name[..i], &name[i..]),
        _ => (name, ""),
    };
    if n > 1 {
        format!("{stem} (drive copy {stamp} {n}){ext}")
    } else {
        format!("{stem} (drive copy {stamp}){ext}")
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn reserved_names_with_and_without_extensions() {
        for name in ["CON", "aux.txt", "Nul", "com1", "LPT9.log", "con .txt"] {
            assert!(is_reserved(name), "{name}");
        }
        for name in ["console", "com0", "com10", "lpt", "a.con"] {
            assert!(!is_reserved(name), "{name}");
        }
    }

    #[test]
    fn components_windows_refuses() {
        for bad in [
            "", ".", "..", "a:b", "a?", "x.", "x ", "CON", "a\u{1}b", "a/b",
        ] {
            assert!(component_problem(bad).is_some(), "{bad:?}");
        }
        for good in ["Work", ".hidden", "a b", "Café", "x.y.z"] {
            assert!(component_problem(good).is_none(), "{good:?}");
        }
    }

    #[test]
    fn engine_names_round_trip() {
        assert_eq!(part_target(&part_name("a.txt")), Some("a.txt"));
        assert_eq!(case_target(&case_name("foo.txt")), Some("foo.txt"));
        assert!(is_internal(".a.txt.sweeploom-part") && is_internal(".SweepLoom-Sync"));
        assert!(!is_internal("a.txt"));
        assert_eq!(sanitize("a:b."), "a_b");
        assert_eq!(sanitize("CON"), "_CON");
    }

    #[test]
    fn vault_names_in_any_case() {
        for name in [
            "vault.slv.json",
            "VAULT.SLV.JSON",
            "vault.slv.20261210-090000.unverified.json",
            "vault.slv.v1-backup-2.json",
            "vault.slv.pre-rekey-20261210.json",
            "vault.slv.4f2a.tmp",
        ] {
            assert!(is_vault_name(name), "{name}");
        }
        for name in [
            "vault.slv.lock",
            "my-vault.slv.json",
            "vault.json",
            "notes.json",
        ] {
            assert!(!is_vault_name(name), "{name}");
        }
        assert!(is_vault_lock("vault.slv.lock") && is_vault_lock("VAULT.SLV.LOCK"));
        assert!(!is_vault_lock("vault.slv.json") && !is_vault_lock("vault.slv.lock.bak"));
    }

    #[test]
    fn the_keep_both_name_keeps_the_extension() {
        let stamp = "2026-12-10 1402";
        assert_eq!(
            drive_copy_name("report.docx", stamp, 1),
            "report (drive copy 2026-12-10 1402).docx"
        );
        assert_eq!(
            drive_copy_name("Makefile", stamp, 2),
            "Makefile (drive copy 2026-12-10 1402 2)"
        );
        assert_eq!(
            drive_copy_name(".env", stamp, 1),
            ".env (drive copy 2026-12-10 1402)"
        );
    }
}
