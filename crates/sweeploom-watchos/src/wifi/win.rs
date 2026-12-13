//! Windows: WLAN notifications (ACM and MSM) through `WlanRegisterNotification`, plus the
//! WLAN-AutoConfig event log for the reason text ([`super::win_log`]). Read-only: SweepLoom never
//! connects, disconnects, scans or changes an interface. The callback runs on a wlanapi thread; it
//! copies the notification, maps it ([`super::win_map`]) and hands events to the sink. Security
//! and frame protection of a new link come from the cached BSS list on the "sweeploom-wifi-q"
//! thread ([`super::win_query`]), so the callback never waits on wlanapi.

use std::collections::HashMap;
use std::io;
use std::sync::{Arc, Mutex, MutexGuard, PoisonError};
use std::time::SystemTime;

use crossbeam_channel::{Receiver, Sender};
use windows_sys::Win32::NetworkManagement::WiFi as w;
use windows_sys::core::GUID;

use super::win_map::{Mapper, RawWlan, SOURCE_ACM, SOURCE_MSM, acm, msm};
use super::win_query::{self, Client};
use super::{Backend, Event, Handle, Options, Sink, Stamped, Status, win_log};

/// What the notification callback needs. One listener at a time.
struct Shared {
    sink: Arc<Sink>,
    mapper: Mapper,
    names: HashMap<u128, String>,
    query: Sender<(GUID, String)>,
}

static SHARED: Mutex<Option<Shared>> = Mutex::new(None);

fn shared() -> MutexGuard<'static, Option<Shared>> {
    SHARED.lock().unwrap_or_else(PoisonError::into_inner)
}

fn key(guid: &GUID) -> u128 {
    (u128::from(guid.data1) << 96)
        | (u128::from(guid.data2) << 80)
        | (u128::from(guid.data3) << 64)
        | u128::from(u64::from_be_bytes(guid.data4))
}

/// Send one event from any listener thread.
pub(super) fn emit(event: Event) {
    let sink = shared().as_ref().map(|s| s.sink.clone());
    if let Some(sink) = sink {
        sink(Stamped {
            at: SystemTime::now(),
            event,
        });
    }
}

/// Copy one notification out of wlanapi's memory.
///
/// # Safety
/// `data` must be the notification wlanapi passed to the callback.
unsafe fn copy(data: &w::L2_NOTIFICATION_DATA, iface: String) -> RawWlan {
    let mut raw = RawWlan {
        source: data.NotificationSource,
        code: data.NotificationCode,
        iface,
        ..RawWlan::default()
    };
    let size = usize::try_from(data.dwDataSize).unwrap_or(0);
    let payload = data.pData;
    if payload.is_null() {
        return raw;
    }
    let conn_size = size_of::<w::WLAN_CONNECTION_NOTIFICATION_DATA>() - 2;
    match (raw.source, raw.code) {
        (SOURCE_ACM, acm::CONNECTION_COMPLETE | acm::DISCONNECTED) if size >= conn_size => {
            // SAFETY: for these codes wlanapi passes WLAN_CONNECTION_NOTIFICATION_DATA of `size`
            // bytes; only fields before the trailing profile XML are read.
            let conn = unsafe { &*payload.cast::<w::WLAN_CONNECTION_NOTIFICATION_DATA>() };
            raw.ssid = win_query::ssid_of(&conn.dot11Ssid);
            raw.reason = conn.wlanReasonCode;
        }
        (SOURCE_MSM, msm::SIGNAL_QUALITY_CHANGE) if size >= 4 => {
            // SAFETY: wlanapi passes one ULONG for this code; read it unaligned to be safe.
            raw.quality = Some(unsafe { payload.cast::<u32>().read_unaligned() });
        }
        (SOURCE_MSM, msm::RADIO_STATE_CHANGE) if size >= size_of::<w::WLAN_PHY_RADIO_STATE>() => {
            // SAFETY: wlanapi passes WLAN_PHY_RADIO_STATE for this code.
            let radio = unsafe { &*payload.cast::<w::WLAN_PHY_RADIO_STATE>() };
            raw.radio_on = Some(
                radio.dot11SoftwareRadioState == w::dot11_radio_state_on
                    && radio.dot11HardwareRadioState == w::dot11_radio_state_on,
            );
        }
        (SOURCE_MSM, _) if size >= size_of::<w::WLAN_MSM_NOTIFICATION_DATA>() => {
            // SAFETY: every other MSM code passes WLAN_MSM_NOTIFICATION_DATA.
            let data = unsafe { &*payload.cast::<w::WLAN_MSM_NOTIFICATION_DATA>() };
            raw.ssid = win_query::ssid_of(&data.dot11Ssid);
            raw.bssid = Some(data.dot11MacAddr);
            raw.reason = data.wlanReasonCode;
        }
        _ => {}
    }
    raw
}

unsafe extern "system" fn callback(
    data: *mut w::L2_NOTIFICATION_DATA,
    _context: *mut core::ffi::c_void,
) {
    // SAFETY: wlanapi passes a valid notification for the duration of the call (or null).
    let Some(data) = (unsafe { data.as_ref() }) else {
        return;
    };
    let mut guard = shared();
    let Some(state) = guard.as_mut() else {
        return;
    };
    let id = key(&data.InterfaceGuid);
    let name = state
        .names
        .get(&id)
        .cloned()
        .unwrap_or_else(|| "Wi-Fi".to_owned());
    // SAFETY: `data` is the notification of this callback.
    let raw = unsafe { copy(data, name.clone()) };
    let events = state.mapper.map(&raw);
    if events.iter().any(|e| matches!(e, Event::Connected { .. })) {
        let _ = state.query.try_send((data.InterfaceGuid, name));
    }
    let sink = state.sink.clone();
    drop(guard);
    for event in events {
        sink(Stamped {
            at: SystemTime::now(),
            event,
        });
    }
}

fn register(client: &Client, sources: u32) -> io::Result<()> {
    let call: w::WLAN_NOTIFICATION_CALLBACK = if sources == 0 { None } else { Some(callback) };
    // SAFETY: the callback is a plain function; the context is null (state lives in SHARED).
    let err = unsafe {
        w::WlanRegisterNotification(
            client.raw(),
            sources,
            1,
            call,
            std::ptr::null(),
            std::ptr::null(),
            std::ptr::null_mut(),
        )
    };
    win_query::result(err)
}

fn spawn_query(
    client: Arc<Client>,
    rx: Receiver<(GUID, String)>,
) -> io::Result<std::thread::JoinHandle<()>> {
    std::thread::Builder::new()
        .name("sweeploom-wifi-q".to_owned())
        .spawn(move || {
            for (guid, name) in rx {
                for event in win_query::connected(&client, &guid, name) {
                    emit(event);
                }
            }
        })
}

/// Start the listener.
pub(super) fn start(_opts: Options, sink: Sink) -> io::Result<Handle> {
    let mut guard = shared();
    if guard.is_some() {
        let text = "the Wi-Fi listener is already running";
        return Err(io::Error::new(io::ErrorKind::AlreadyExists, text));
    }
    let client = Arc::new(Client::open()?);
    let ifaces = client.interfaces();
    let (tx, rx) = crossbeam_channel::bounded(16);
    let names = ifaces.iter().map(|(g, n, _)| (key(g), n.clone())).collect();
    let sink = Arc::new(sink);
    let query = tx.clone();
    *guard = Some(Shared {
        sink: sink.clone(),
        mapper: Mapper::default(),
        names,
        query,
    });
    drop(guard);
    let stamp = |event| {
        sink(Stamped {
            at: SystemTime::now(),
            event,
        })
    };
    let sources = w::WLAN_NOTIFICATION_SOURCE_ACM | w::WLAN_NOTIFICATION_SOURCE_MSM;
    // The query thread first: once notifications are registered, a failure must undo them.
    let thread = match spawn_query(client.clone(), rx) {
        Ok(thread) => thread,
        Err(e) => {
            *shared() = None;
            return Err(e);
        }
    };
    if let Err(e) = register(&client, sources) {
        // Both senders gone (the state's and ours), so the query thread ends.
        *shared() = None;
        drop(tx);
        let _ = thread.join();
        return Err(e);
    }
    stamp(Event::Status(if ifaces.is_empty() {
        Status::NoAdapter
    } else {
        Status::Listening(Backend::WindowsWlan)
    }));
    let log = win_log::subscribe();
    if log.is_none() {
        let why = "the WLAN-AutoConfig log is not readable";
        stamp(Event::Status(Status::ReasonsUnavailable(why)));
    }
    for (guid, name, up) in &ifaces {
        if *up {
            let _ = tx.try_send((*guid, name.clone()));
        }
    }
    drop(tx);
    Ok(Handle::new(move || {
        drop(log);
        let _ = register(&client, w::WLAN_NOTIFICATION_SOURCE_NONE);
        // Dropping the state drops the last query sender, so the query thread ends.
        *shared() = None;
        let _ = thread.join();
        drop(client);
    }))
}
