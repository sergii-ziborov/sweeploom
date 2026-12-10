//! Folder picker on its own STA thread. Owner: A2.
//!
//! Windows (feature `ui`): `IFileOpenDialog` with `FOS_PICKFOLDERS` on a thread of its own, so the
//! egui loop never blocks while the dialog is open. Elsewhere the receiver is already filled with an
//! `Unsupported` error.

use std::io;
use std::path::{Path, PathBuf};

use crossbeam_channel::Receiver;

/// Ask for a folder. The receiver yields once: `Ok(Some(path))`, `Ok(None)` when cancelled.
/// `owner` is the main window's HWND. `start` is the folder the dialog opens in, when it exists.
#[must_use]
pub fn pick_folder_async(
    title: &str,
    start: Option<&Path>,
    owner: Option<isize>,
) -> Receiver<io::Result<Option<PathBuf>>> {
    imp::pick(title, start, owner)
}

#[cfg(all(windows, feature = "ui"))]
mod imp {
    use std::io;
    use std::path::{Path, PathBuf};

    use crossbeam_channel::{Receiver, Sender};
    use windows::Win32::Foundation::{ERROR_CANCELLED, HWND};
    use windows::Win32::System::Com::{
        CLSCTX_INPROC_SERVER, COINIT_APARTMENTTHREADED, CoCreateInstance, CoInitializeEx,
        CoTaskMemFree, CoUninitialize, IBindCtx,
    };
    use windows::Win32::UI::Shell::{
        FOS_FORCEFILESYSTEM, FOS_PATHMUSTEXIST, FOS_PICKFOLDERS, FileOpenDialog, IFileOpenDialog,
        IShellItem, SHCreateItemFromParsingName, SIGDN_FILESYSPATH,
    };
    use windows::core::{HRESULT, HSTRING};

    type Answer = io::Result<Option<PathBuf>>;

    fn other(error: windows::core::Error) -> io::Error {
        io::Error::other(error.message())
    }

    /// The person closed the dialog: `HRESULT_FROM_WIN32(ERROR_CANCELLED)`.
    pub(super) fn is_cancel(code: HRESULT) -> bool {
        code == HRESULT::from_win32(ERROR_CANCELLED.0)
    }

    fn show(
        title: &str,
        start: Option<&Path>,
        owner: Option<isize>,
    ) -> windows::core::Result<Option<PathBuf>> {
        // SAFETY: COM calls on this thread, which initialized an STA before calling; every interface
        // pointer comes from the API and is released by its wrapper's Drop; the path string is freed
        // with `CoTaskMemFree` exactly once.
        unsafe {
            let dialog: IFileOpenDialog =
                CoCreateInstance(&FileOpenDialog, None, CLSCTX_INPROC_SERVER)?;
            let options = dialog.GetOptions()?;
            dialog
                .SetOptions(options | FOS_PICKFOLDERS | FOS_FORCEFILESYSTEM | FOS_PATHMUSTEXIST)?;
            dialog.SetTitle(&HSTRING::from(title))?;
            if let Some(start) = start.filter(|path| path.is_dir()) {
                let folder: windows::core::Result<IShellItem> = SHCreateItemFromParsingName(
                    &HSTRING::from(start.as_os_str()),
                    None::<&IBindCtx>,
                );
                if let Ok(folder) = folder {
                    dialog.SetFolder(&folder)?;
                }
            }
            let parent = owner.map_or_else(HWND::default, |hwnd| HWND(hwnd as *mut _));
            if let Err(error) = dialog.Show(Some(parent)) {
                return if is_cancel(error.code()) {
                    Ok(None)
                } else {
                    Err(error)
                };
            }
            let item = dialog.GetResult()?;
            let name = item.GetDisplayName(SIGDN_FILESYSPATH)?;
            let path = name.to_string();
            CoTaskMemFree(Some(name.0.cast_const().cast()));
            path.map(|text| Some(PathBuf::from(text)))
                .map_err(|_| windows::core::Error::from(windows::Win32::Foundation::E_UNEXPECTED))
        }
    }

    fn run(title: &str, start: Option<&Path>, owner: Option<isize>) -> Answer {
        // SAFETY: balanced with `CoUninitialize` below; only when initialization succeeded.
        let init = unsafe { CoInitializeEx(None, COINIT_APARTMENTTHREADED) };
        if init.is_err() {
            return Err(other(windows::core::Error::from(init)));
        }
        let answer = show(title, start, owner).map_err(other);
        // SAFETY: pairs the successful `CoInitializeEx` above; every COM object is gone by now.
        unsafe { CoUninitialize() };
        answer
    }

    pub(super) fn pick(
        title: &str,
        start: Option<&Path>,
        owner: Option<isize>,
    ) -> Receiver<Answer> {
        let (tx, rx): (Sender<Answer>, _) = crossbeam_channel::bounded(1);
        let (title, start) = (title.to_owned(), start.map(Path::to_path_buf));
        let sender = tx.clone();
        let spawned = std::thread::Builder::new()
            .name("sweeploom-picker".into())
            .spawn(move || {
                let _ = sender.send(run(&title, start.as_deref(), owner));
            });
        if let Err(error) = spawned {
            let _ = tx.send(Err(error));
        }
        rx
    }
}

#[cfg(not(all(windows, feature = "ui")))]
mod imp {
    use std::io;
    use std::path::{Path, PathBuf};

    use crossbeam_channel::Receiver;

    pub(super) fn pick(
        _title: &str,
        _start: Option<&Path>,
        _owner: Option<isize>,
    ) -> Receiver<io::Result<Option<PathBuf>>> {
        let (tx, rx) = crossbeam_channel::bounded(1);
        let _ = tx.send(Err(io::Error::new(
            io::ErrorKind::Unsupported,
            "the folder picker is available on Windows and macOS only",
        )));
        rx
    }
}

#[cfg(test)]
mod tests {
    #[cfg(not(all(windows, feature = "ui")))]
    #[test]
    fn without_the_ui_feature_or_off_windows_the_answer_is_unsupported_at_once() {
        let rx = super::pick_folder_async("Choose", None, None);
        let answer = rx.try_recv().expect("an answer is already waiting");
        assert_eq!(answer.unwrap_err().kind(), std::io::ErrorKind::Unsupported);
    }

    // A test must never open the dialog: it would appear on the desktop of whoever runs the gates.
    #[cfg(all(windows, feature = "ui"))]
    #[test]
    fn only_the_cancel_code_counts_as_a_cancel() {
        use windows::Win32::Foundation::{E_FAIL, ERROR_CANCELLED};
        use windows::core::HRESULT;

        use super::imp::is_cancel;

        assert!(is_cancel(HRESULT::from_win32(ERROR_CANCELLED.0)));
        assert!(is_cancel(HRESULT(0x8007_04C7_u32 as i32)));
        assert!(!is_cancel(E_FAIL));
        assert!(!is_cancel(HRESULT(0)));
    }
}
