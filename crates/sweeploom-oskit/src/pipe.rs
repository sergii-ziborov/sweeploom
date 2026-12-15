//! A local named pipe for JSON lines (feature `pipe`). The GUI control pipe uses it.
//!
//! The server end is created with `FILE_FLAG_FIRST_PIPE_INSTANCE` (a squatter that took the name
//! first makes [`Pipe::serve`] fail with [`PipeError::Taken`]), refuses remote clients, and has a
//! DACL that admits SYSTEM and one user SID only. A client checks the server with
//! [`Pipe::server_pid`], [`image_of`] and [`sid_of`] before it sends anything. Line splitting
//! (with the 1 MiB cap) and the image comparison are pure and work on every platform; the pipe
//! itself is Windows only.

use std::collections::VecDeque;
use std::fmt;
use std::path::Path;

/// The longest line either end accepts, newline included.
pub const MAX_LINE_BYTES: usize = 1024 * 1024;

/// Why a pipe call failed.
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum PipeError {
    /// Another process already serves this name (`FILE_FLAG_FIRST_PIPE_INSTANCE` failed).
    Taken,
    /// Nobody serves this name.
    NotFound,
    /// The other end closed the pipe.
    Closed,
    /// A line was longer than [`MAX_LINE_BYTES`].
    TooLong,
    /// The wait ended first.
    Timeout,
    /// No pipe on this platform.
    Unsupported,
    /// Anything else, with the call and the OS error number.
    Os(String),
}

impl fmt::Display for PipeError {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        match self {
            Self::Taken => f.write_str("another process already serves this pipe"),
            Self::NotFound => f.write_str("nobody serves this pipe"),
            Self::Closed => f.write_str("the pipe closed"),
            Self::TooLong => f.write_str("line too long"),
            Self::Timeout => f.write_str("the pipe timed out"),
            Self::Unsupported => f.write_str("named pipes are not available here"),
            Self::Os(text) => f.write_str(text),
        }
    }
}

impl std::error::Error for PipeError {}

/// The full path of a pipe name.
#[must_use]
pub fn full_name(name: &str) -> String {
    format!("\\\\.\\pipe\\{name}")
}

/// The name of the GUI control pipe of the user `sid`.
#[must_use]
pub fn control_name(sid: &str) -> String {
    format!("sweeploom-keyd-{sid}")
}

/// The DACL of a pipe that only SYSTEM and the user `sid` may open. No Administrators entry.
#[must_use]
pub fn sddl(sid: &str) -> String {
    format!("D:P(A;;GA;;;SY)(A;;GRGW;;;{sid})")
}

/// Splits a byte stream into UTF-8 lines of at most [`MAX_LINE_BYTES`].
#[derive(Debug, Default)]
pub struct Lines {
    pending: Vec<u8>,
    ready: VecDeque<String>,
}

impl Lines {
    /// Add `bytes`. A line over the cap is an error, and so is a partial line over it.
    pub fn feed(&mut self, bytes: &[u8]) -> Result<(), PipeError> {
        self.pending.extend_from_slice(bytes);
        while let Some(end) = self.pending.iter().position(|b| *b == b'\n') {
            let line = zeroize::Zeroizing::new(self.pending.drain(..=end).collect::<Vec<u8>>());
            if line.len() > MAX_LINE_BYTES {
                return Err(PipeError::TooLong);
            }
            let text = String::from_utf8_lossy(&line[..line.len() - 1]);
            self.ready.push_back(text.trim_end_matches('\r').to_owned());
        }
        if self.pending.len() > MAX_LINE_BYTES {
            return Err(PipeError::TooLong);
        }
        Ok(())
    }

    /// The oldest complete line.
    pub fn pop(&mut self) -> Option<String> {
        self.ready.pop_front()
    }
}

impl Drop for Lines {
    /// Bytes that were read but not taken are wiped: a line can hold a passphrase.
    fn drop(&mut self) {
        zeroize::Zeroize::zeroize(&mut self.pending);
        for line in &mut self.ready {
            zeroize::Zeroize::zeroize(line);
        }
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
#[path = "pipe_proc.rs"]
mod proc;

#[cfg(windows)]
pub use proc::{current_sid, image_of, sid_of};
#[cfg(windows)]
pub use sys::Pipe;

#[cfg(windows)]
impl Pipe {
    /// The next line, read until `deadline`. A closed pipe, a line over the cap or the deadline
    /// is an error.
    pub fn read_line(
        &self,
        lines: &mut Lines,
        deadline: std::time::Instant,
    ) -> Result<String, PipeError> {
        // Wiped on drop: a line can hold a passphrase.
        let mut buffer = zeroize::Zeroizing::new(vec![0u8; 16 * 1024]);
        loop {
            if let Some(line) = lines.pop() {
                return Ok(line);
            }
            let left = deadline.saturating_duration_since(std::time::Instant::now());
            if left.is_zero() {
                return Err(PipeError::Timeout);
            }
            match self.read(&mut buffer, Some(left))? {
                0 => return Err(PipeError::Closed),
                count => lines.feed(&buffer[..count])?,
            }
        }
    }
}

#[cfg(test)]
#[path = "pipe_tests.rs"]
mod tests;
