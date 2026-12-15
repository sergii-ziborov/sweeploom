//! The client of the SweepLoom GUI control pipe (`\\.\pipe\sweeploom-keyd-<SID>`).
//!
//! Before it sends anything, the client checks the server: its executable must be
//! `sweeploom-gui.exe` in the directory of this executable, and it must run as this user. There
//! is no override: an agent controls the environment of the processes it starts. When the GUI
//! is not running or the check fails, every call answers [`GUI_MISSING`] and nothing falls back to
//! files.

use std::path::{Path, PathBuf};
use std::time::Duration;

use sweeploom_oskit::pipe::same_image;
use sweeploom_vault::{
    ConsentChannel, ControlOutcome, ControlRequest, ControlRow, Error, GUI_MISSING, Pending, Result,
};
use zeroize::Zeroizing;

/// Time on top of the waiter's own budget for the GUI's answer to arrive.
const GRACE: Duration = Duration::from_secs(5);
/// How long approve and deny wait for the GUI (it runs Argon2 on the passphrase).
const ANSWER: Duration = Duration::from_secs(60);

/// Consent through the GUI: the production [`ConsentChannel`].
pub(crate) struct PipeConsent;

impl ConsentChannel for PipeConsent {
    fn ask(&self, request: &Pending, timeout: Duration) -> Result<()> {
        let line = exchange(&ControlRequest::Consent(request.clone()), timeout + GRACE)?;
        ControlOutcome::decode(&line)
            .map_err(|_| update())?
            .into_result()
    }
}

/// Ask the GUI to approve `id` after it checked `passphrase`. `false`: refused.
pub(crate) fn approve(id: &str, passphrase: Zeroizing<String>) -> Result<bool> {
    let request = ControlRequest::Approve {
        id: id.to_owned(),
        passphrase,
    };
    let line = exchange(&request, ANSWER)?;
    sweeploom_vault::decode_ok(&line).map_err(|_| update())
}

/// Ask the GUI to deny `id`. `false`: no such request.
pub(crate) fn deny(id: &str) -> Result<bool> {
    let line = exchange(&ControlRequest::Deny { id: id.to_owned() }, ANSWER)?;
    sweeploom_vault::decode_ok(&line).map_err(|_| update())
}

/// The GUI's own row for `id`; `None` when no such request waits there.
pub(crate) fn show(id: &str) -> Result<Option<ControlRow>> {
    let line = exchange(&ControlRequest::Show { id: id.to_owned() }, ANSWER)?;
    let rows = sweeploom_vault::decode_rows(&line).map_err(|_| update())?;
    Ok(rows.into_iter().find(|row| row.id == id))
}

/// The GUI's rows of every waiting request.
pub(crate) fn list() -> Result<Vec<ControlRow>> {
    let line = exchange(&ControlRequest::List, ANSWER)?;
    sweeploom_vault::decode_rows(&line).map_err(|_| update())
}

fn missing(why: &str) -> Error {
    Error::Bad(format!("{GUI_MISSING} ({why})"))
}

fn update() -> Error {
    Error::Bad(
        "the SweepLoom app answered in a format this version does not know; update SweepLoom"
            .to_owned(),
    )
}

/// The GUI executables a server may be: the ones next to `exe`.
#[must_use]
#[cfg_attr(not(windows), allow(dead_code))]
pub(crate) fn gui_images(exe: &Path) -> Vec<PathBuf> {
    let Some(dir) = exe.parent() else {
        return Vec::new();
    };
    vec![dir.join(format!("sweeploom-gui{}", std::env::consts::EXE_SUFFIX))]
}

/// The server is one of `expected` and runs as `me`. Pure, so tests can feed it anything.
#[cfg_attr(not(windows), allow(dead_code))]
pub(crate) fn check_server(
    image: Option<&Path>,
    sid: Option<&str>,
    expected: &[PathBuf],
    me: &str,
) -> std::result::Result<(), &'static str> {
    let image = image.ok_or("the pipe server cannot be identified")?;
    if !expected
        .iter()
        .any(|gui| gui.is_file() && same_image(image, gui))
    {
        return Err("the pipe server is not the SweepLoom app next to this program");
    }
    if sid != Some(me) {
        return Err("the pipe server runs as another user");
    }
    Ok(())
}

#[cfg(windows)]
fn exchange(request: &ControlRequest, wait: Duration) -> Result<String> {
    use sweeploom_oskit::pipe::{control_name, current_sid};

    let me = current_sid().map_err(|_| missing("no user SID"))?;
    exchange_on(&control_name(&me), &me, request, wait)
}

/// Connect to `name`, check the server, send `request`, read one answer line.
#[cfg(windows)]
fn exchange_on(name: &str, me: &str, request: &ControlRequest, wait: Duration) -> Result<String> {
    use std::time::Instant;

    use sweeploom_oskit::pipe::{Lines, Pipe, PipeError, image_of, sid_of};

    let pipe = Pipe::connect(name, Instant::now() + Duration::from_secs(2))
        .map_err(|_| missing("the app is not running"))?;
    let pid = pipe.server_pid();
    let image = pid.and_then(image_of);
    let sid = pid.and_then(|pid| sid_of(pid).ok());
    let exe = std::env::current_exe().map_err(|_| missing("this program has no path"))?;
    check_server(image.as_deref(), sid.as_deref(), &gui_images(&exe), me).map_err(missing)?;
    pipe.write_line(&request.encode())
        .map_err(|_| missing("the app closed the pipe"))?;
    match pipe.read_line(&mut Lines::default(), Instant::now() + wait) {
        Ok(line) => Ok(line),
        Err(PipeError::Timeout) => Err(Error::Timeout),
        Err(_) => Err(missing("the app closed the pipe")),
    }
}

#[cfg(not(windows))]
fn exchange(_request: &ControlRequest, _wait: Duration) -> Result<String> {
    Err(missing(
        "approvals need the SweepLoom app on Windows in this version",
    ))
}

#[cfg(test)]
mod tests {
    use super::*;

    fn fake_gui(tag: &str) -> (PathBuf, PathBuf) {
        let dir =
            std::env::temp_dir().join(format!("sweeploom-control-{tag}-{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&dir);
        std::fs::create_dir_all(&dir).unwrap();
        let exe = dir.join(format!("sweeploom{}", std::env::consts::EXE_SUFFIX));
        let gui = gui_images(&exe).remove(0);
        std::fs::write(&exe, b"cli").unwrap();
        std::fs::write(&gui, b"gui").unwrap();
        (dir, exe)
    }

    #[test]
    fn the_gui_is_looked_for_next_to_this_program_only() {
        let exe = Path::new("C:\\tools\\bin\\sweeploom.exe");
        let images = gui_images(exe);
        assert_eq!(images.len(), 1);
        assert_eq!(images[0].parent(), exe.parent());
        assert!(images[0].to_string_lossy().contains("sweeploom-gui"));
    }

    #[test]
    fn a_server_with_another_image_is_refused() {
        let (dir, exe) = fake_gui("image");
        let expected = gui_images(&exe);
        assert_eq!(
            check_server(
                Some(&expected[0]),
                Some("S-1-5-21-7"),
                &expected,
                "S-1-5-21-7"
            ),
            Ok(())
        );
        let other = dir.join("evil-gui.exe");
        std::fs::write(&other, b"x").unwrap();
        assert!(check_server(Some(&other), Some("S-1-5-21-7"), &expected, "S-1-5-21-7").is_err());
        assert!(check_server(Some(&exe), Some("S-1-5-21-7"), &expected, "S-1-5-21-7").is_err());
        assert!(check_server(None, Some("S-1-5-21-7"), &expected, "S-1-5-21-7").is_err());
        assert!(check_server(Some(&expected[0]), Some("S-1-5-21-7"), &[], "S-1-5-21-7").is_err());
        let _ = std::fs::remove_dir_all(dir);
    }

    #[test]
    fn a_server_under_another_user_is_refused() {
        let (dir, exe) = fake_gui("sid");
        let expected = gui_images(&exe);
        let error = check_server(
            Some(&expected[0]),
            Some("S-1-5-18"),
            &expected,
            "S-1-5-21-7",
        );
        assert_eq!(error, Err("the pipe server runs as another user"));
        assert!(check_server(Some(&expected[0]), None, &expected, "S-1-5-21-7").is_err());
        let _ = std::fs::remove_dir_all(dir);
    }

    #[cfg(windows)]
    #[test]
    fn a_real_pipe_served_by_another_program_gets_nothing() {
        use std::time::{Duration, Instant};

        use sweeploom_oskit::pipe::{Lines, Pipe, current_sid};

        let me = current_sid().unwrap();
        let name = format!("sweeploom-control-test-{}", std::process::id());
        let server = Pipe::serve(&name, &me, true).unwrap();
        let listener = std::thread::spawn(move || {
            // The client may connect, refuse the server and leave before this thread looks
            // (`ERROR_NO_DATA`, `false`): it sent nothing either way.
            if !server.wait_client(Duration::from_secs(5)).unwrap() {
                return Some(sweeploom_oskit::pipe::PipeError::Closed);
            }
            let quiet = Instant::now() + Duration::from_millis(500);
            server.read_line(&mut Lines::default(), quiet).err()
        });
        let request = ControlRequest::Approve {
            id: "ab".to_owned(),
            passphrase: Zeroizing::new("never-sent".to_owned()),
        };
        let error = exchange_on(&name, &me, &request, Duration::from_secs(1)).unwrap_err();
        assert!(error.to_string().starts_with(GUI_MISSING), "{error}");
        assert!(
            error.to_string().contains("not the SweepLoom app"),
            "{error}"
        );
        let read = listener.join().unwrap();
        assert!(read.is_some(), "the fake server must receive no line");
    }

    #[test]
    fn a_missing_gui_names_itself_and_never_reads_files() {
        let text = missing("the app is not running").to_string();
        assert!(text.starts_with(GUI_MISSING), "{text}");
    }
}
