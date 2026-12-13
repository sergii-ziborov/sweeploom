//! The starting state of the helper's PowerShell, independent of the user. Owner: D2.
//!
//! The child starts from an empty environment: the system root from
//! `GetSystemDirectoryW`, a module path that holds only the system modules (so nothing in
//! the user's `Documents\WindowsPowerShell\Modules` can be auto-loaded in place of
//! `Get-Disk`), the temp folder, and the validated `SL_*` values. The script is wrapped in
//! one script block so a `throw` in the prologue ends the whole run: `-Command -` runs
//! stdin line by line and would otherwise go on to the next line.

/// The whole script as one statement: a `throw` anywhere stops everything after it.
/// Templates never contain blank lines, which would end the block early.
#[must_use]
pub fn wrap(script: &str) -> String {
    let body = script.trim_end_matches('\n');
    format!("& {{\n{body}\n}}\n\n")
}

/// The child's whole environment: `SystemRoot` and `windir` from the system folder, the
/// system module path only, `TEMP`/`TMP` when known, then `extra`.
#[must_use]
pub fn child_env(
    system_dir: &str,
    temp: Option<&str>,
    extra: &[(&str, String)],
) -> Vec<(String, String)> {
    let dir = system_dir.trim_end_matches('\\');
    let root = dir.rsplit_once('\\').map_or(dir, |(root, _)| root);
    let mut env = vec![
        ("SystemRoot".to_owned(), root.to_owned()),
        ("windir".to_owned(), root.to_owned()),
        (
            "PSModulePath".to_owned(),
            format!(r"{dir}\WindowsPowerShell\v1.0\Modules"),
        ),
    ];
    for name in ["TEMP", "TMP"] {
        if let Some(temp) = temp {
            env.push((name.to_owned(), temp.to_owned()));
        }
    }
    env.extend(extra.iter().map(|(k, v)| ((*k).to_owned(), v.clone())));
    env
}

/// `powershell.exe` in the system folder.
#[must_use]
pub fn powershell_in(system_dir: &str) -> std::path::PathBuf {
    std::path::Path::new(system_dir).join(r"WindowsPowerShell\v1.0\powershell.exe")
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn the_script_is_one_block_without_blank_lines() {
        let wrapped = wrap("a\nb\n");
        assert_eq!(wrapped, "& {\na\nb\n}\n\n");
        let body = &wrapped[..wrapped.len() - 2];
        assert!(!body.contains("\n\n"));
    }

    #[test]
    fn the_environment_comes_from_the_system_folder_only() {
        let env = child_env(
            r"C:\Windows\System32",
            Some(r"C:\Temp"),
            &[("SL_DISK", "1".to_owned())],
        );
        let get = |k: &str| env.iter().find(|(n, _)| n == k).map(|(_, v)| v.as_str());
        assert_eq!(get("SystemRoot"), Some(r"C:\Windows"));
        assert_eq!(get("windir"), Some(r"C:\Windows"));
        assert_eq!(
            get("PSModulePath"),
            Some(r"C:\Windows\System32\WindowsPowerShell\v1.0\Modules")
        );
        assert_eq!(get("SL_DISK"), Some("1"));
        assert!(get("USERPROFILE").is_none());
        assert!(
            powershell_in(r"C:\Windows\System32")
                .ends_with(r"WindowsPowerShell\v1.0\powershell.exe")
        );
    }
}
