//! The named pipe between the GUI and the helper. Owner: D2.
//!
//! The helper is the server: one instance, remote clients refused, a DACL that admits
//! SYSTEM, Administrators and the GUI's user only. The GUI is the client and checks that
//! the server is the process it launched; the helper checks the client's PID and image.
//! Both ends are overlapped so a reader thread and a writer can share the handle. Line
//! splitting (with the 1 MiB cap) and the image comparison are pure.

use std::path::Path;

use crate::DiskError;
use crate::protocol::MAX_LINE_BYTES;

/// The full path of a pipe name.
#[must_use]
pub fn full_name(name: &str) -> String {
    format!("\\\\.\\pipe\\{name}")
}

/// The DACL of the helper's pipe for the GUI user `sid`.
#[must_use]
pub fn sddl(sid: &str) -> String {
    format!("D:P(A;;GA;;;SY)(A;;GA;;;BA)(A;;GRGW;;;{sid})")
}

/// Splits a byte stream into UTF-8 lines of at most [`MAX_LINE_BYTES`].
#[derive(Debug, Default)]
pub struct Lines {
    pending: Vec<u8>,
}

impl Lines {
    /// Add `bytes`; return the lines they complete, without the newline.
    pub fn feed(&mut self, bytes: &[u8]) -> Result<Vec<String>, DiskError> {
        self.pending.extend_from_slice(bytes);
        let mut lines = Vec::new();
        while let Some(end) = self.pending.iter().position(|b| *b == b'\n') {
            let line: Vec<u8> = self.pending.drain(..=end).collect();
            if line.len() > MAX_LINE_BYTES {
                return Err(DiskError::Parse("line too long".into()));
            }
            let text = String::from_utf8_lossy(&line[..line.len() - 1]);
            lines.push(text.trim_end_matches('\r').to_owned());
        }
        if self.pending.len() > MAX_LINE_BYTES {
            return Err(DiskError::Parse("line too long".into()));
        }
        Ok(lines)
    }
}

/// Two executable paths name the same file: canonical, case-insensitive.
#[must_use]
pub fn same_image(a: &Path, b: &Path) -> bool {
    let canon = |p: &Path| {
        let full = std::fs::canonicalize(p).unwrap_or_else(|_| p.to_path_buf());
        let text = full.to_string_lossy().to_lowercase();
        text.strip_prefix("\\\\?\\")
            .map_or(text.clone(), str::to_owned)
    };
    canon(a) == canon(b)
}

#[cfg(windows)]
#[path = "pipe_sys.rs"]
mod sys;

#[cfg(windows)]
pub use sys::{Pipe, current_sid, image_of};

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn names_and_dacl() {
        assert_eq!(
            full_name("sweeploom-diskop-ab"),
            "\\\\.\\pipe\\sweeploom-diskop-ab"
        );
        assert_eq!(
            sddl("S-1-5-21-1-2-3-1001"),
            "D:P(A;;GA;;;SY)(A;;GA;;;BA)(A;;GRGW;;;S-1-5-21-1-2-3-1001)"
        );
    }

    #[test]
    fn lines_split_across_reads() {
        let mut lines = Lines::default();
        assert!(lines.feed(b"{\"t\":").unwrap().is_empty());
        assert_eq!(
            lines.feed(b"1}\r\n{}\nrest").unwrap(),
            vec!["{\"t\":1}", "{}"]
        );
        assert_eq!(lines.feed(b"\n").unwrap(), vec!["rest"]);
    }

    #[test]
    fn a_line_over_one_mib_is_an_error() {
        let mut lines = Lines::default();
        let big = vec![b'x'; MAX_LINE_BYTES + 1];
        assert!(lines.feed(&big).is_err());
        let mut lines = Lines::default();
        let mut exact = vec![b'x'; MAX_LINE_BYTES - 1];
        exact.push(b'\n');
        assert_eq!(lines.feed(&exact).unwrap().len(), 1);
    }

    #[test]
    fn images_compare_without_case() {
        let exe = std::env::current_exe().unwrap();
        let upper = std::path::PathBuf::from(exe.to_string_lossy().to_uppercase());
        if cfg!(windows) {
            assert!(same_image(&exe, &upper));
        }
        assert!(!same_image(&exe, Path::new("other.exe")));
    }
}
