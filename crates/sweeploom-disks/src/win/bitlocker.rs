//! BitLocker state from the shell property, without admin. Owner: D1.
//!
//! `read` runs one PowerShell script that asks `Shell.Application` for
//! `System.Volume.BitLockerProtection` of each lettered volume, with a 5 s timeout. The
//! snapshot never waits for it: `refresh_async` runs it on a thread at most once a minute and
//! `cached` hands the last answer to the next snapshot.

use std::sync::Mutex;
use std::time::{Duration, Instant};

use crate::model_volume::BitLocker;

/// How long a PowerShell answer is reused.
const FRESH: Duration = Duration::from_secs(60);

/// Map the shell property: 1, 3 and 5 are on, 2 is off, 6 is locked; anything else is unknown.
/// The helper's boot-sector check is the final word before any destructive change.
#[must_use]
pub fn map_value(value: i64) -> BitLocker {
    match value {
        1 | 3 | 5 => BitLocker::On,
        2 => BitLocker::Off,
        6 => BitLocker::Locked,
        _ => BitLocker::Unknown,
    }
}

/// Parse the `X=value` lines the script prints. Lines that do not fit are ignored.
#[must_use]
pub fn parse_output(text: &str) -> Vec<(char, BitLocker)> {
    text.lines()
        .filter_map(|line| {
            let (letter, value) = line.trim().split_once('=')?;
            let mut chars = letter.chars();
            let letter = chars.next().filter(char::is_ascii_uppercase)?;
            chars.next().is_none().then_some(())?;
            Some((letter, map_value(value.trim().parse().unwrap_or(-1))))
        })
        .collect()
}

/// The script text for `letters`. Only `A` to `Z` are used, so nothing else can reach the
/// script; `None` when no letter remains.
#[must_use]
pub fn script(letters: &[char]) -> Option<String> {
    let list: Vec<String> = letters
        .iter()
        .filter(|letter| letter.is_ascii_uppercase())
        .map(|letter| format!("'{letter}'"))
        .collect();
    if list.is_empty() {
        return None;
    }
    Some(format!(
        "$ErrorActionPreference='SilentlyContinue'\n\
         $ns = (New-Object -ComObject Shell.Application).NameSpace(17)\n\
         foreach ($l in @({})) {{\n\
         \x20 $i = $ns.ParseName($l + ':')\n\
         \x20 if ($i) {{ Write-Output ($l + '=' + $i.ExtendedProperty('System.Volume.BitLockerProtection')) }}\n\
         }}\n",
        list.join(",")
    ))
}

/// State per lettered volume. One PowerShell read per call, 5 s timeout.
#[must_use]
pub fn read(letters: &[char]) -> Vec<(char, BitLocker)> {
    run(letters).unwrap_or_default()
}

#[cfg(windows)]
fn run(letters: &[char]) -> Option<Vec<(char, BitLocker)>> {
    use std::io::{Read, Write};
    use std::os::windows::process::CommandExt;
    use std::process::{Command, Stdio};
    const CREATE_NO_WINDOW: u32 = 0x0800_0000;
    let script = script(letters)?;
    let root = std::env::var_os("SystemRoot")?;
    let exe = std::path::Path::new(&root).join(r"System32\WindowsPowerShell\v1.0\powershell.exe");
    let mut child = Command::new(exe)
        .args(["-NoLogo", "-NoProfile", "-NonInteractive", "-Command", "-"])
        .stdin(Stdio::piped())
        .stdout(Stdio::piped())
        .stderr(Stdio::null())
        .creation_flags(CREATE_NO_WINDOW)
        .spawn()
        .ok()?;
    if let Some(mut stdin) = child.stdin.take() {
        let _ = stdin.write_all(script.as_bytes());
    }
    let mut stdout = child.stdout.take()?;
    let (tx, rx) = std::sync::mpsc::channel();
    std::thread::spawn(move || {
        let mut text = String::new();
        let _ = stdout.read_to_string(&mut text);
        let _ = tx.send(text);
    });
    if let Ok(text) = rx.recv_timeout(Duration::from_secs(5)) {
        let _ = child.wait();
        Some(parse_output(&text))
    } else {
        let _ = child.kill();
        let _ = child.wait();
        None
    }
}

#[cfg(not(windows))]
fn run(_letters: &[char]) -> Option<Vec<(char, BitLocker)>> {
    None
}

struct Cache {
    at: Option<Instant>,
    values: Vec<(char, BitLocker)>,
    running: bool,
}

static CACHE: Mutex<Cache> = Mutex::new(Cache {
    at: None,
    values: Vec::new(),
    running: false,
});

fn cache() -> std::sync::MutexGuard<'static, Cache> {
    CACHE
        .lock()
        .unwrap_or_else(std::sync::PoisonError::into_inner)
}

/// The last answer, empty before the first read finished.
#[must_use]
pub fn cached() -> Vec<(char, BitLocker)> {
    cache().values.clone()
}

/// Ask again on a background thread, unless a read is running or the last answer is under a
/// minute old. Never blocks the caller.
pub fn refresh_async(letters: Vec<char>) {
    {
        let mut state = cache();
        let fresh = state.at.is_some_and(|at| at.elapsed() < FRESH);
        if state.running || fresh || letters.is_empty() {
            return;
        }
        state.running = true;
    }
    let spawned = std::thread::Builder::new()
        .name("disks-bitlocker".to_owned())
        .spawn(move || {
            let values = run(&letters);
            let mut state = cache();
            state.running = false;
            state.at = Some(Instant::now());
            if let Some(values) = values {
                state.values = values;
            }
        });
    if spawned.is_err() {
        cache().running = false;
    }
}
