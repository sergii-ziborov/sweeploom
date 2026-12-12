//! Windows: future events 8001 (connected) and 8003 (disconnected) of the WLAN-AutoConfig
//! operational log, for the reason text and the security words. Read-only; any account can read
//! this log. The callback renders the event as XML and [`super::evt_xml`] parses it.

use windows_sys::Win32::System::EventLog as ev;

use super::{evt_xml, win};

const CHANNEL: &str = "Microsoft-Windows-WLAN-AutoConfig/Operational";
const QUERY: &str = "*[System[(EventID=8001 or EventID=8003)]]";

fn wide(text: &str) -> Vec<u16> {
    text.encode_utf16().chain(std::iter::once(0)).collect()
}

/// A live subscription; dropping it ends it (`EvtClose` waits for a running callback).
pub(super) struct Subscription(ev::EVT_HANDLE);

// SAFETY: an event-log handle may be closed from any thread.
unsafe impl Send for Subscription {}

impl Drop for Subscription {
    fn drop(&mut self) {
        // SAFETY: the handle is open and closed once.
        unsafe { ev::EvtClose(self.0) };
    }
}

/// The event as UTF-16 XML.
fn render(event: ev::EVT_HANDLE) -> Option<String> {
    let (mut used, mut count) = (0u32, 0u32);
    // SAFETY: a size query with no buffer; it fails with "insufficient buffer" and sets `used`.
    unsafe {
        ev::EvtRender(
            0,
            event,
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
    let mut buf = vec![0u16; (used as usize).div_ceil(2)];
    let bytes = u32::try_from(buf.len() * 2).ok()?;
    // SAFETY: `buf` is writable for `bytes` bytes.
    let ok = unsafe {
        ev::EvtRender(
            0,
            event,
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

unsafe extern "system" fn callback(
    action: ev::EVT_SUBSCRIBE_NOTIFY_ACTION,
    _context: *const core::ffi::c_void,
    event: ev::EVT_HANDLE,
) -> u32 {
    if action != ev::EvtSubscribeActionDeliver {
        return 0;
    }
    let facts = render(event).as_deref().and_then(evt_xml::parse);
    if let Some(event) = facts.as_ref().and_then(evt_xml::event) {
        win::emit(event);
    }
    0
}

/// Subscribe to future 8001 and 8003 events. `None` when the log cannot be read.
pub(super) fn subscribe() -> Option<Subscription> {
    let (channel, query) = (wide(CHANNEL), wide(QUERY));
    // SAFETY: both strings are NUL-terminated and live for the call; the context is null and
    // the callback is a plain function.
    let handle = unsafe {
        ev::EvtSubscribe(
            0,
            std::ptr::null_mut(),
            channel.as_ptr(),
            query.as_ptr(),
            0,
            std::ptr::null(),
            Some(callback),
            ev::EvtSubscribeToFutureEvents,
        )
    };
    (handle != 0).then_some(Subscription(handle))
}
