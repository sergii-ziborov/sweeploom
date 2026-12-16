//! Display driver resets ("Display driver stopped responding and has recovered", System log,
//! provider "Display", event 4101) in the last 30 days, through the event log API. The query
//! takes 40-60 ms, so it runs on a short-lived thread at most every 10 minutes and the sampler
//! only picks up the answer. Any account can read the System log; nothing is started.

use std::sync::mpsc::{self, Receiver, TryRecvError};
use std::time::{Duration, Instant};

use windows_sys::Win32::Foundation::{ERROR_NO_MORE_ITEMS, GetLastError};
use windows_sys::Win32::System::EventLog as ev;

use super::ffi::wide;
use super::gpu_match::ResetLog;
use crate::gpu_kind::parse_event_time;

const CHANNEL: &str = "System";
const QUERY: &str = "*[System[Provider[@Name='Display'] and (EventID=4101) and \
                     TimeCreated[timediff(@SystemTime) <= 2592000000]]]";
/// How often the log is read again.
pub const EVERY: Duration = Duration::from_secs(600);
/// Events counted at most.
const MAX_EVENTS: u32 = 1000;
const BATCH: usize = 16;
/// The longest one batch may take, ms.
const BATCH_TIMEOUT_MS: u32 = 5_000;

/// An event-log handle, closed on drop.
struct Evt(ev::EVT_HANDLE);

impl Drop for Evt {
    fn drop(&mut self) {
        if self.0 != 0 {
            // SAFETY: the handle is open and closed once.
            unsafe { ev::EvtClose(self.0) };
        }
    }
}

/// The event as XML.
fn render(event: &Evt) -> Option<String> {
    let (mut used, mut count) = (0_u32, 0_u32);
    // SAFETY: a size query with no buffer; it fails with "insufficient buffer" and sets `used`.
    unsafe {
        ev::EvtRender(
            0,
            event.0,
            ev::EvtRenderEventXml,
            0,
            std::ptr::null_mut(),
            &raw mut used,
            &raw mut count,
        )
    };
    if used == 0 || used > 1 << 20 {
        return None;
    }
    let mut buf = vec![0_u16; (used as usize).div_ceil(2)];
    let bytes = u32::try_from(buf.len() * 2).ok()?;
    // SAFETY: `buf` is writable for `bytes` bytes.
    let ok = unsafe {
        ev::EvtRender(
            0,
            event.0,
            ev::EvtRenderEventXml,
            bytes,
            buf.as_mut_ptr().cast(),
            &raw mut used,
            &raw mut count,
        )
    };
    if ok == 0 {
        return None;
    }
    let end = buf.iter().position(|c| *c == 0).unwrap_or(buf.len());
    Some(String::from_utf16_lossy(&buf[..end]))
}

/// Count the resets of the last 30 days, newest first, and read the time of the newest. `None`
/// when the log cannot be read.
#[must_use]
pub fn query() -> Option<ResetLog> {
    let (channel, query) = (wide(CHANNEL), wide(QUERY));
    let flags = ev::EvtQueryChannelPath | ev::EvtQueryReverseDirection;
    // SAFETY: both strings are NUL-terminated and live for the call; session 0 is this machine.
    let results = Evt(unsafe { ev::EvtQuery(0, channel.as_ptr(), query.as_ptr(), flags) });
    if results.0 == 0 {
        return None;
    }
    let mut log = ResetLog::default();
    while log.count < MAX_EVENTS {
        let mut raw = [0_isize; BATCH];
        let mut got = 0_u32;
        // SAFETY: `raw` holds BATCH handles and `got` is a valid out pointer.
        let ok = unsafe {
            ev::EvtNext(
                results.0,
                BATCH as u32,
                raw.as_mut_ptr(),
                BATCH_TIMEOUT_MS,
                0,
                &raw mut got,
            )
        };
        if ok == 0 {
            // SAFETY: reads this thread's last error, right after the failed call.
            let error = unsafe { GetLastError() };
            return (error == ERROR_NO_MORE_ITEMS).then_some(log);
        }
        // Every returned handle is owned here and closed when `events` drops.
        let events: Vec<Evt> = raw[..(got as usize).min(BATCH)]
            .iter()
            .map(|h| Evt(*h))
            .collect();
        if log.count == 0 {
            log.last_unix = events
                .first()
                .and_then(render)
                .as_deref()
                .and_then(parse_event_time);
        }
        if events.is_empty() {
            break;
        }
        log.count = (log.count + got).min(MAX_EVENTS);
    }
    Some(log)
}

/// Reads the log on a thread now and then; the sampler polls it.
#[derive(Default)]
pub struct TdrWorker {
    rx: Option<Receiver<Option<ResetLog>>>,
    last: Option<ResetLog>,
    at: Option<Instant>,
}

impl TdrWorker {
    /// The latest count, once one arrived. Starts a read on the first call and then every
    /// [`EVERY`]; a read that fails keeps the previous count.
    pub fn poll(&mut self, now: Instant) -> Option<&ResetLog> {
        if let Some(rx) = &self.rx {
            match rx.try_recv() {
                Ok(log) => {
                    if log.is_some() {
                        self.last = log;
                    }
                    self.rx = None;
                }
                Err(TryRecvError::Disconnected) => self.rx = None,
                Err(TryRecvError::Empty) => {}
            }
        }
        let due = self
            .at
            .is_none_or(|at| now.saturating_duration_since(at) >= EVERY);
        if self.rx.is_none() && due {
            self.at = Some(now);
            let (tx, rx) = mpsc::channel();
            let spawned = std::thread::Builder::new()
                .name("sweeploom-gpu-log".to_owned())
                .spawn(move || {
                    // The sampler may be gone by now; then nobody needs the answer.
                    let _ = tx.send(query());
                });
            if spawned.is_ok() {
                self.rx = Some(rx);
            }
        }
        self.last.as_ref()
    }
}
