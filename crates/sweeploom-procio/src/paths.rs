//! Pure path and access decoding shared by the platform backends.

use crate::OpenKind;

/// `FILE_READ_DATA`.
const FILE_READ_DATA: u32 = 0x1;
/// `FILE_WRITE_DATA` or `FILE_APPEND_DATA`.
const FILE_WRITE_ANY: u32 = 0x2 | 0x4;

/// Render a `GetFinalPathNameByHandleW` result for people.
///
/// `\\?\C:\x` → `C:\x`, `\\?\UNC\s\x` → `\\s\x`. Volume GUID forms
/// (`\\?\Volume{…}\x`) and NT forms (`\Device\HarddiskVolume3\x`) have no
/// drive letter and stay as they are.
pub(crate) fn display_path(raw: &str) -> String {
    if let Some(rest) = raw.strip_prefix(r"\\?\UNC\") {
        return format!(r"\\{rest}");
    }
    if let Some(rest) = raw.strip_prefix(r"\\?\")
        && has_drive(rest)
    {
        return rest.to_owned();
    }
    raw.to_owned()
}

fn has_drive(path: &str) -> bool {
    let bytes = path.as_bytes();
    bytes.len() >= 2 && bytes[0].is_ascii_alphabetic() && bytes[1] == b':'
}

/// Windows handle access mask → (read, write). Directories report neither.
pub(crate) fn windows_access(granted: u32, kind: OpenKind) -> (bool, bool) {
    match kind {
        OpenKind::Dir => (false, false),
        OpenKind::File => (granted & FILE_READ_DATA != 0, granted & FILE_WRITE_ANY != 0),
    }
}

/// Linux `/proc/<pid>/fdinfo/<n>` text → (read, write) from the octal `flags:`.
pub(crate) fn fdinfo_access(text: &str, kind: OpenKind) -> (bool, bool) {
    let flags = text
        .lines()
        .find_map(|line| line.strip_prefix("flags:"))
        .and_then(|value| u32::from_str_radix(value.trim(), 8).ok());
    match (kind, flags.map(|value| value & 0o3)) {
        (OpenKind::Dir, _) | (_, None) => (false, false),
        (OpenKind::File, Some(0)) => (true, false),
        (OpenKind::File, Some(1)) => (false, true),
        (OpenKind::File, Some(_)) => (true, true),
    }
}

/// macOS `fi_openflags` → (read, write): `FREAD` 1, `FWRITE` 2.
pub(crate) fn bsd_access(open_flags: u32, kind: OpenKind) -> (bool, bool) {
    match kind {
        OpenKind::Dir => (false, false),
        OpenKind::File => (open_flags & 1 != 0, open_flags & 2 != 0),
    }
}

/// Linux link targets that are not files on a disk.
pub(crate) fn linux_keeps(target: &str) -> bool {
    target.starts_with('/')
        && !["/dev/", "/proc/", "/sys/"]
            .iter()
            .any(|prefix| target.starts_with(prefix))
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn dos_unc_guid_and_nt_forms() {
        assert_eq!(display_path(r"\\?\C:\x\y.txt"), r"C:\x\y.txt");
        assert_eq!(display_path(r"\\?\UNC\server\share\x"), r"\\server\share\x");
        let guid = r"\\?\Volume{0a1b2c3d-0000-0000-0000-100000000000}\x";
        assert_eq!(display_path(guid), guid);
        let nt = r"\Device\HarddiskVolume3\x";
        assert_eq!(display_path(nt), nt);
        assert_eq!(display_path(r"C:\plain"), r"C:\plain");
    }

    #[test]
    fn read_write_only_for_files() {
        assert_eq!(windows_access(0x0012_019F, OpenKind::File), (true, true));
        assert_eq!(windows_access(0x0012_0089, OpenKind::File), (true, false));
        assert_eq!(windows_access(0x0012_0116, OpenKind::File), (false, true));
        assert_eq!(windows_access(0x0012_019F, OpenKind::Dir), (false, false));
        assert_eq!(bsd_access(3, OpenKind::File), (true, true));
        assert_eq!(bsd_access(1, OpenKind::File), (true, false));
        assert_eq!(bsd_access(3, OpenKind::Dir), (false, false));
    }

    #[test]
    fn fdinfo_flags_are_octal() {
        let text = "pos:\t0\nflags:\t0100002\nmnt_id:\t29\n";
        assert_eq!(fdinfo_access(text, OpenKind::File), (true, true));
        assert_eq!(
            fdinfo_access("flags:\t0100000\n", OpenKind::File),
            (true, false)
        );
        assert_eq!(
            fdinfo_access("flags:\t02000001\n", OpenKind::File),
            (false, true)
        );
        assert_eq!(
            fdinfo_access("flags:\t0100002\n", OpenKind::Dir),
            (false, false)
        );
        assert_eq!(fdinfo_access("", OpenKind::File), (false, false));
    }

    #[test]
    fn linux_skips_pseudo_files() {
        assert!(linux_keeps("/home/a/b.txt"));
        assert!(!linux_keeps("socket:[1]"));
        assert!(!linux_keeps("/dev/null"));
        assert!(!linux_keeps("/proc/1/status"));
        assert!(!linux_keeps("anon_inode:[eventfd]"));
    }
}
