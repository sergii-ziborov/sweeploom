//! macOS and Linux: mounted volumes for auto-start, polled by the caller every 5 s.
//!
//! There is no volume GUID, so `guid_path` carries the mount point. There is no volume serial
//! either: drives are matched by their marker file.

use std::io;
use std::path::Path;

use crate::Ident;

fn ident_for(mount: &Path, fs: &str) -> Ident {
    let label = mount
        .file_name()
        .map(|name| name.to_string_lossy().into_owned())
        .unwrap_or_default();
    Ident {
        guid_path: mount.to_string_lossy().into_owned(),
        serial: None,
        fs: fs.to_owned(),
        label,
        size: 0,
        mounts: vec![mount.to_path_buf()],
        removable_media: false,
        locked: false,
    }
}

/// `\040`-style escapes of `mountinfo` fields.
fn unescape(field: &str) -> String {
    let mut out = String::with_capacity(field.len());
    let mut chars = field.chars().peekable();
    while let Some(c) = chars.next() {
        if c == '\\' {
            let digits: String = chars.clone().take(3).collect();
            if digits.len() == 3
                && let Ok(code) = u8::from_str_radix(&digits, 8)
            {
                out.push(char::from(code));
                chars.nth(2);
                continue;
            }
        }
        out.push(c);
    }
    out
}

/// Removable-looking mounts in the text of `/proc/self/mountinfo`.
#[cfg_attr(not(target_os = "linux"), allow(dead_code))]
pub(crate) fn parse_mountinfo(text: &str) -> Vec<Ident> {
    const ROOTS: [&str; 3] = ["/media/", "/run/media/", "/mnt/"];
    text.lines()
        .filter_map(|line| {
            let (before, after) = line.split_once(" - ")?;
            let mount = unescape(before.split(' ').nth(4)?);
            let mut tail = after.split(' ');
            let (fs, source) = (tail.next()?, tail.next()?);
            (source.starts_with("/dev/") && ROOTS.iter().any(|root| mount.starts_with(root)))
                .then(|| ident_for(Path::new(&mount), fs))
        })
        .collect()
}

/// Mounted volumes on macOS (`/Volumes`) and Linux (`mountinfo`); empty elsewhere.
pub fn poll_mounts() -> io::Result<Vec<Ident>> {
    #[cfg(target_os = "macos")]
    {
        let mut found = Vec::new();
        for entry in std::fs::read_dir("/Volumes")? {
            let path = entry?.path();
            // The boot volume is a symlink to `/`.
            if !path.is_symlink() && path.is_dir() {
                found.push(ident_for(&path, ""));
            }
        }
        Ok(found)
    }
    #[cfg(target_os = "linux")]
    {
        Ok(parse_mountinfo(&std::fs::read_to_string(
            "/proc/self/mountinfo",
        )?))
    }
    #[cfg(not(any(target_os = "macos", target_os = "linux")))]
    {
        Ok(Vec::new())
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn mountinfo_keeps_only_removable_looking_mounts_and_decodes_escapes() {
        let text = "\
36 35 98:0 / / rw - ext4 /dev/sda1 rw
40 36 8:17 / /media/me/My\\040Stick rw,nosuid - vfat /dev/sdb1 rw
41 36 8:33 / /run/media/me/KEY rw - exfat /dev/sdc1 rw
42 36 0:30 / /mnt/share rw - nfs server:/x rw
43 36 8:49 / /home rw - ext4 /dev/sdd1 rw
garbage";
        let found = parse_mountinfo(text);
        assert_eq!(found.len(), 2);
        assert_eq!(found[0].guid_path, "/media/me/My Stick");
        assert_eq!(found[0].label, "My Stick");
        assert_eq!(found[0].fs, "vfat");
        assert_eq!(found[1].label, "KEY");
        assert!(found.iter().all(|i| i.serial.is_none() && !i.locked));
    }
}
