//! macOS: CoreWLAN events through a `CWEventDelegate`, and (opt-in) deauth and disassoc lines of
//! the unified log ([`super::mac_stream`]). Read-only: SweepLoom never associates, disassociates
//! or scans. CoreWLAN calls the delegate on its own queue; no run loop and no polling.
//!
//! CoreWLAN gives no disconnect reason. Network names and access points need Location Services;
//! without them the events still arrive, with names hidden.

use std::io;
use std::sync::{Arc, Mutex, PoisonError};
use std::time::SystemTime;

use objc2::rc::Retained;
use objc2::runtime::{NSObject, NSObjectProtocol, ProtocolObject};
use objc2::{AllocAnyThread, DefinedClass, define_class, msg_send};
use objc2_core_wlan::{CWEventDelegate, CWEventType, CWInterface, CWSecurity, CWWiFiClient};
use objc2_foundation::NSString;

use super::{Backend, Event, Handle, Mac, Options, Pmf, Security, Sink, Ssid, Stamped, Status};

/// What the delegate keeps between events.
#[derive(Default)]
struct Link {
    up: bool,
    bssid: Option<Mac>,
    hidden_told: bool,
}

/// The delegate's state.
struct Ivars {
    sink: Arc<Sink>,
    link: Mutex<Link>,
}

fn stamp(sink: &Sink, event: Event) {
    sink(Stamped {
        at: SystemTime::now(),
        event,
    });
}

/// `aa:bb:cc:dd:ee:ff` as an address.
fn mac_of(text: &str) -> Option<Mac> {
    let mut out = [0u8; 6];
    let mut parts = text.split(':');
    for slot in &mut out {
        *slot = u8::from_str_radix(parts.next()?, 16).ok()?;
    }
    parts.next().is_none().then_some(Mac(out))
}

const fn security_of(sec: CWSecurity) -> Security {
    match sec.0 {
        0 => Security::Open,
        1 | 6 => Security::Wep,
        2 | 3 | 7 | 8 => Security::WpaTkip,
        4 | 5 => Security::Wpa2Personal,
        9 | 10 => Security::Wpa2Enterprise,
        11 => Security::Wpa3Personal,
        12 => Security::Wpa3Enterprise,
        13 => Security::Wpa3Transition,
        14 | 15 => Security::Owe,
        _ => Security::Unknown,
    }
}

/// RSSI in dBm to quality 0-100 (-100 is 0, -50 is 100).
fn quality(rssi: isize) -> u8 {
    u8::try_from((2 * (rssi + 100)).clamp(0, 100)).unwrap_or(0)
}

fn interface(name: &NSString) -> Option<Retained<CWInterface>> {
    // SAFETY: the shared client lives for the process; the lookup only reads.
    unsafe { CWWiFiClient::sharedWiFiClient().interfaceWithName(Some(name)) }
}

define_class!(
    #[unsafe(super(NSObject))]
    #[name = "SweepLoomWifiDelegate"]
    #[ivars = Ivars]
    struct Delegate;

    unsafe impl NSObjectProtocol for Delegate {}

    unsafe impl CWEventDelegate for Delegate {
        #[unsafe(method(linkDidChangeForWiFiInterfaceWithName:))]
        fn link_did_change(&self, name: &NSString) {
            self.link_changed(name);
        }

        #[unsafe(method(bssidDidChangeForWiFiInterfaceWithName:))]
        fn bssid_did_change(&self, name: &NSString) {
            self.bssid_changed(name);
        }

        #[unsafe(method(powerStateDidChangeForWiFiInterfaceWithName:))]
        fn power_did_change(&self, name: &NSString) {
            if let Some(iface) = interface(name) {
                // SAFETY: a plain property read on a live interface object.
                let on = unsafe { iface.powerOn() };
                let iface = name.to_string();
                stamp(&self.ivars().sink, Event::Radio { iface, on });
            }
        }
    }
);

impl Delegate {
    fn new(sink: Arc<Sink>) -> Retained<Self> {
        let link = Mutex::new(Link::default());
        let this = Self::alloc().set_ivars(Ivars { sink, link });
        // SAFETY: NSObject's `init` on a freshly allocated instance.
        unsafe { msg_send![super(this), init] }
    }

    /// The Connected event of the current link, when there is one.
    fn connected(&self, name: &str, iface: &CWInterface, link: &mut Link) -> Option<Event> {
        // SAFETY: plain property reads on a live interface object.
        let (rssi, ssid, bssid, sec) = unsafe {
            (
                iface.rssiValue(),
                iface.ssid(),
                iface.bssid(),
                iface.security(),
            )
        };
        if rssi == 0 && bssid.is_none() {
            return None;
        }
        let bssid = bssid.and_then(|b| mac_of(&b.to_string()));
        if ssid.is_none() && !link.hidden_told {
            link.hidden_told = true;
            let why = "Location Services are off for SweepLoom";
            stamp(&self.ivars().sink, Event::Status(Status::NamesHidden(why)));
        }
        link.bssid = bssid;
        let ssid = ssid.map(|s| Ssid(s.to_string().into_bytes()));
        let security = security_of(sec);
        let wpa3 = matches!(security, Security::Wpa3Personal | Security::Wpa3Enterprise);
        let pmf = if wpa3 { Pmf::Required } else { Pmf::Unknown };
        let iface = name.to_owned();
        Some(Event::Connected {
            iface,
            ssid,
            bssid,
            security,
            pmf,
        })
    }

    fn link_changed(&self, name: &NSString) {
        let Some(iface) = interface(name) else {
            return;
        };
        let name = name.to_string();
        let mut link = self
            .ivars()
            .link
            .lock()
            .unwrap_or_else(PoisonError::into_inner);
        let event = match self.connected(&name, &iface, &mut link) {
            Some(event) => {
                link.up = true;
                event
            }
            None if link.up => {
                link.up = false;
                Event::Disconnected {
                    iface: name,
                    bssid: link.bssid.take(),
                    by_ap: None,
                    reason: None,
                    os_code: None,
                    os_text: None,
                }
            }
            None => return,
        };
        drop(link);
        stamp(&self.ivars().sink, event);
    }

    fn bssid_changed(&self, name: &NSString) {
        let Some(iface) = interface(name) else {
            return;
        };
        // SAFETY: plain property reads on a live interface object.
        let (bssid, rssi) = unsafe { (iface.bssid(), iface.rssiValue()) };
        let bssid = bssid.and_then(|b| mac_of(&b.to_string()));
        let mut link = self
            .ivars()
            .link
            .lock()
            .unwrap_or_else(PoisonError::into_inner);
        if !link.up || bssid.is_none() || bssid == link.bssid {
            return;
        }
        link.bssid = bssid;
        drop(link);
        let (sink, iface) = (&self.ivars().sink, name.to_string());
        stamp(
            sink,
            Event::Roam {
                iface: iface.clone(),
                start: false,
                bssid,
            },
        );
        stamp(
            sink,
            Event::Signal {
                iface,
                quality: quality(rssi),
            },
        );
    }
}

/// Objects CoreWLAN uses from its own queue; kept alive until the handle drops.
struct Live {
    client: Retained<CWWiFiClient>,
    _delegate: Retained<Delegate>,
}

// SAFETY: CWWiFiClient is documented as thread-safe; the delegate's state is behind a Mutex.
unsafe impl Send for Live {}

/// Start the listener.
pub(super) fn start(opts: Options, sink: Sink) -> io::Result<Handle> {
    let sink = Arc::new(sink);
    let delegate = Delegate::new(sink.clone());
    // SAFETY: the shared client lives for the process.
    let client = unsafe { CWWiFiClient::sharedWiFiClient() };
    let proto = ProtocolObject::<dyn CWEventDelegate>::from_ref(&*delegate);
    // SAFETY: the delegate is live and implements the protocol; `Live` keeps it alive until the
    // monitoring stops and the delegate is cleared.
    unsafe { client.setDelegate(Some(proto.as_ref())) };
    let kinds = [
        CWEventType::LinkDidChange,
        CWEventType::BSSIDDidChange,
        CWEventType::PowerDidChange,
    ];
    for kind in kinds {
        // SAFETY: monitoring only registers for notifications.
        unsafe { client.startMonitoringEventWithType_error(kind) }
            .map_err(|e| io::Error::other(e.localizedDescription().to_string()))?;
    }
    let log = if opts.mac_log {
        super::mac_stream::start(sink.clone())
    } else {
        Err("CoreWLAN gives no reasons")
    };
    let backend = if log.is_ok() {
        Backend::MacCoreWlanLog
    } else {
        Backend::MacCoreWlan
    };
    stamp(&sink, Event::Status(Status::Listening(backend)));
    if let Err(why) = log {
        stamp(&sink, Event::Status(Status::ReasonsUnavailable(why)));
    }
    let log = log.ok();
    // SAFETY: the default interface lookup only reads.
    let name = unsafe { client.interface().and_then(|i| i.interfaceName()) };
    if let Some(name) = name {
        delegate.link_changed(&name);
    }
    let live = Live {
        client,
        _delegate: delegate,
    };
    Ok(Handle::new(move || {
        // SAFETY: stops the notifications this handle started, then clears the delegate.
        unsafe {
            let _ = live.client.stopMonitoringAllEventsAndReturnError();
            live.client.setDelegate(None);
        }
        drop(log);
        drop(live);
    }))
}
