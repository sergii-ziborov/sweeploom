//! Running a fixed PowerShell template with parameters only through `SL_*` variables.
//! Owner: D2.
//!
//! `powershell.exe` from the system folder (never `PATH`), no profile, script on stdin,
//! no window, inside a job object that kills it when the helper goes away. Inherited
//! `SL_*` variables are removed first. Line classification is pure and tested everywhere.

use std::sync::atomic::AtomicBool;
use std::time::Duration;

use serde_json::Value;

use crate::DiskError;

/// One line of template output.
#[derive(Clone, Debug, PartialEq)]
pub enum PsLine {
    /// An `@@` JSON object.
    Event(Value),
    /// A percent from a verbose progress line, with the line.
    Progress(f32, String),
    /// Any other output.
    Log(String),
}

/// The percent in "... 42% complete" or "Percent complete: 42.5%", if any.
#[must_use]
pub fn percent_of(line: &str) -> Option<f32> {
    let lower = line.to_ascii_lowercase();
    if !lower.contains("complete") {
        return None;
    }
    let at = lower.find('%')?;
    let digits: String = lower[..at]
        .trim_end()
        .chars()
        .rev()
        .take_while(|c| c.is_ascii_digit() || *c == '.')
        .collect::<Vec<_>>()
        .into_iter()
        .rev()
        .collect();
    digits
        .parse::<f32>()
        .ok()
        .filter(|p| (0.0..=100.0).contains(p))
}

/// Sort a stdout line into an event, a progress step or a log line.
#[must_use]
pub fn classify(line: &str) -> PsLine {
    let line = line.trim_end_matches(['\r', '\n']);
    if let Some(json) = line.strip_prefix("@@")
        && let Ok(value) = serde_json::from_str::<Value>(json)
    {
        return PsLine::Event(value);
    }
    match percent_of(line) {
        Some(pct) => PsLine::Progress(pct, line.trim().to_owned()),
        None => PsLine::Log(line.trim().to_owned()),
    }
}

/// The first 400 characters of an error text.
#[must_use]
pub fn short(text: &str) -> String {
    let text = text.trim();
    let mut out: String = text.chars().take(400).collect();
    if out.len() < text.len() {
        out.push('\u{2026}');
    }
    out
}

/// Run `script` (built from `ps_scripts`) with `env`. Lines go to `on_line` as they come.
/// `Cancelled` when `cancel` is set, `Timeout` after `timeout`, `Helper` with the error
/// text when PowerShell fails.
pub fn run(
    script: &str,
    env: &[(&str, String)],
    timeout: Duration,
    cancel: &AtomicBool,
    on_line: &mut dyn FnMut(PsLine),
) -> Result<(), DiskError> {
    #[cfg(windows)]
    {
        imp::run(script, env, timeout, cancel, on_line)
    }
    #[cfg(not(windows))]
    {
        let _ = (script, env, timeout, cancel, on_line);
        Err(DiskError::Unsupported("PowerShell is Windows only"))
    }
}

#[cfg(windows)]
mod imp {
    use std::io::{BufRead, BufReader, Write};
    use std::os::windows::io::AsRawHandle;
    use std::os::windows::process::CommandExt;
    use std::process::{Child, Command, Stdio};
    use std::sync::atomic::{AtomicBool, Ordering};
    use std::time::{Duration, Instant};

    use crossbeam_channel::{Receiver, unbounded};
    use windows_sys::Win32::Foundation::{CloseHandle, HANDLE};
    use windows_sys::Win32::System::JobObjects::{
        AssignProcessToJobObject, CreateJobObjectW, JOB_OBJECT_LIMIT_KILL_ON_JOB_CLOSE,
        JOBOBJECT_EXTENDED_LIMIT_INFORMATION, JobObjectExtendedLimitInformation,
        SetInformationJobObject, TerminateJobObject,
    };
    use windows_sys::Win32::System::Threading::CREATE_NO_WINDOW;

    use super::{PsLine, classify, short};
    use crate::DiskError;

    /// A job object that kills its processes when closed.
    struct Job(HANDLE);

    impl Job {
        fn new() -> Option<Self> {
            // SAFETY: plain Win32 calls on a handle this function owns; the info struct
            // is zeroed and sized as the API expects.
            unsafe {
                let job = CreateJobObjectW(std::ptr::null(), std::ptr::null());
                if job.is_null() {
                    return None;
                }
                let mut info: JOBOBJECT_EXTENDED_LIMIT_INFORMATION = std::mem::zeroed();
                info.BasicLimitInformation.LimitFlags = JOB_OBJECT_LIMIT_KILL_ON_JOB_CLOSE;
                SetInformationJobObject(
                    job,
                    JobObjectExtendedLimitInformation,
                    std::ptr::from_ref(&info).cast(),
                    std::mem::size_of::<JOBOBJECT_EXTENDED_LIMIT_INFORMATION>() as u32,
                );
                Some(Self(job))
            }
        }

        fn add(&self, child: &Child) {
            // SAFETY: both handles are valid while `self` and `child` live.
            unsafe { AssignProcessToJobObject(self.0, child.as_raw_handle() as HANDLE) };
        }

        fn kill(&self) {
            // SAFETY: the job handle is valid while `self` lives.
            unsafe { TerminateJobObject(self.0, 1) };
        }
    }

    impl Drop for Job {
        fn drop(&mut self) {
            // SAFETY: the handle came from CreateJobObjectW and is closed once.
            unsafe { CloseHandle(self.0) };
        }
    }

    fn powershell() -> std::path::PathBuf {
        let root = std::env::var_os("SystemRoot").unwrap_or_else(|| "C:\\Windows".into());
        std::path::Path::new(&root).join("System32\\WindowsPowerShell\\v1.0\\powershell.exe")
    }

    fn pump(reader: impl std::io::Read + Send + 'static, err: bool) -> Receiver<(bool, String)> {
        let (tx, rx) = unbounded();
        std::thread::spawn(move || {
            for line in BufReader::new(reader).lines().map_while(Result::ok) {
                if tx.send((err, line)).is_err() {
                    break;
                }
            }
        });
        rx
    }

    /// Start PowerShell with only validated `SL_*` values, inside a kill-on-close job, and
    /// hand it the script on stdin.
    fn spawn(script: &str, env: &[(&str, String)]) -> Result<(Child, Option<Job>), DiskError> {
        let mut command = Command::new(powershell());
        command
            .args([
                "-NoLogo",
                "-NoProfile",
                "-NonInteractive",
                "-ExecutionPolicy",
                "Bypass",
            ])
            .args(["-Command", "-"])
            .creation_flags(CREATE_NO_WINDOW)
            .stdin(Stdio::piped())
            .stdout(Stdio::piped())
            .stderr(Stdio::piped());
        for (key, _) in std::env::vars_os() {
            if key
                .to_string_lossy()
                .to_ascii_uppercase()
                .starts_with("SL_")
            {
                command.env_remove(key);
            }
        }
        command.envs(env.iter().map(|(k, v)| (*k, v.as_str())));
        let mut child = command.spawn().map_err(|e| DiskError::Io(e.to_string()))?;
        let job = Job::new();
        if let Some(job) = &job {
            job.add(&child);
        }
        if let Some(mut stdin) = child.stdin.take() {
            stdin
                .write_all(script.as_bytes())
                .map_err(|e| DiskError::Io(e.to_string()))?;
        }
        Ok((child, job))
    }

    pub(super) fn run(
        script: &str,
        env: &[(&str, String)],
        timeout: Duration,
        cancel: &AtomicBool,
        on_line: &mut dyn FnMut(PsLine),
    ) -> Result<(), DiskError> {
        let (mut child, job) = spawn(script, env)?;
        let out = pump(
            child
                .stdout
                .take()
                .ok_or(DiskError::Io("no stdout".into()))?,
            false,
        );
        let err = pump(
            child
                .stderr
                .take()
                .ok_or(DiskError::Io("no stderr".into()))?,
            true,
        );
        let deadline = Instant::now() + timeout;
        let mut errors = String::new();
        let stop = |job: &Option<Job>, child: &mut Child| {
            if let Some(job) = job {
                job.kill();
            }
            let _ = child.kill();
            let _ = child.wait();
        };
        let mut open = (true, true);
        while open.0 || open.1 {
            if cancel.load(Ordering::Relaxed) {
                stop(&job, &mut child);
                return Err(DiskError::Cancelled);
            }
            if Instant::now() > deadline {
                stop(&job, &mut child);
                return Err(DiskError::Timeout);
            }
            let next = crossbeam_channel::select! {
                recv(out) -> m => m.map_err(|_| 0),
                recv(err) -> m => m.map_err(|_| 1),
                default(Duration::from_millis(100)) => Err(2),
            };
            match next {
                Ok((true, line)) => {
                    errors.push_str(&line);
                    errors.push('\n');
                    on_line(PsLine::Log(line));
                }
                Ok((false, line)) => on_line(classify(&line)),
                Err(0) => open.0 = false,
                Err(1) => open.1 = false,
                Err(_) => {}
            }
        }
        let status = child.wait().map_err(|e| DiskError::Io(e.to_string()))?;
        if status.success() && errors.trim().is_empty() {
            Ok(())
        } else {
            Err(DiskError::Helper {
                code: status.code().unwrap_or(-1),
                text: short(if errors.trim().is_empty() {
                    "PowerShell failed."
                } else {
                    &errors
                }),
            })
        }
    }
}

#[cfg(test)]
#[path = "ps_tests.rs"]
mod tests;
