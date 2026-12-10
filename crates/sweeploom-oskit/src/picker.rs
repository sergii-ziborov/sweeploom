//! Folder picker on its own STA thread. Owner: A2.
//!
//! **Stub.** The receiver is already filled with an `Unsupported` error.

use std::io;
use std::path::{Path, PathBuf};

use crossbeam_channel::Receiver;

/// Ask for a folder. The receiver yields once: `Ok(Some(path))`, `Ok(None)` when cancelled.
/// `owner` is the main window's HWND.
#[must_use]
pub fn pick_folder_async(
    _title: &str,
    _start: Option<&Path>,
    _owner: Option<isize>,
) -> Receiver<io::Result<Option<PathBuf>>> {
    let (tx, rx) = crossbeam_channel::bounded(1);
    let _ = tx.send(Err(io::Error::new(
        io::ErrorKind::Unsupported,
        "the folder picker is not built yet",
    )));
    rx
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn the_stub_answers_at_once_with_unsupported() {
        let rx = pick_folder_async("Choose", None, None);
        let answer = rx.try_recv().expect("an answer is already waiting");
        assert_eq!(answer.unwrap_err().kind(), io::ErrorKind::Unsupported);
    }
}
