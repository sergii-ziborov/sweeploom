//! macOS (opt-in): `log stream` for deauth and disassoc lines, parsed by [`super::mac_log`]. The
//! child is SweepLoom's own and ends with the handle. Admin accounts can read these lines; others
//! get a refusal and the Rules tab says so.

use std::io::{BufRead, BufReader, Read};
use std::process::{Child, Command, Stdio};
use std::sync::Arc;
use std::time::{Duration, SystemTime};

use super::{Event, Mac, Sink, Stamped, mac_log};

/// The `log stream` child; dropping it ends it.
pub(super) struct LogChild {
    child: Child,
    thread: Option<std::thread::JoinHandle<()>>,
}

impl Drop for LogChild {
    fn drop(&mut self) {
        let _ = self.child.kill();
        let _ = self.child.wait();
        if let Some(thread) = self.thread.take() {
            let _ = thread.join();
        }
    }
}

/// One parsed line as an event. The log rarely shows our own address, so `da` stays zero.
fn mgmt(hit: &mac_log::Hit) -> Event {
    let none = Mac([0; 6]);
    Event::Mgmt {
        iface: "Wi-Fi".to_owned(),
        frame: hit.frame,
        sa: hit.mac.unwrap_or(none),
        da: none,
        bssid: hit.mac.unwrap_or(none),
        reason: hit.reason,
        protected: false,
        unprotected_dropped: false,
        monitor: false,
    }
}

/// Start `log stream`. The reason when it cannot start or ends within a second.
pub(super) fn start(sink: Arc<Sink>) -> Result<LogChild, &'static str> {
    let mut child = Command::new("/usr/bin/log")
        .args([
            "stream",
            "--style",
            "ndjson",
            "--predicate",
            mac_log::PREDICATE,
        ])
        .stdin(Stdio::null())
        .stdout(Stdio::piped())
        .stderr(Stdio::piped())
        .spawn()
        .map_err(|_| "the log command is missing")?;
    std::thread::sleep(Duration::from_secs(1));
    if let Ok(Some(_)) = child.try_wait() {
        let mut text = String::new();
        if let Some(mut err) = child.stderr.take() {
            let _ = err.read_to_string(&mut text);
        }
        return Err(if mac_log::refused(&text) {
            "macOS lets only administrator accounts read the system log"
        } else {
            "the log command ended"
        });
    }
    let stdout = child.stdout.take().ok_or("the log command has no output")?;
    let thread = std::thread::Builder::new()
        .name("sweeploom-wifi-log".to_owned())
        .spawn(move || {
            for line in BufReader::new(stdout).lines() {
                let Ok(line) = line else { break };
                if let Some(hit) = mac_log::parse(&line) {
                    sink(Stamped {
                        at: SystemTime::now(),
                        event: mgmt(&hit),
                    });
                }
            }
        })
        .ok();
    Ok(LogChild { child, thread })
}
