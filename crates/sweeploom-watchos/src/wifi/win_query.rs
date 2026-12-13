//! Windows: read-only wlanapi queries. The interface list, the current connection and the
//! cached BSS list (the last scan Windows did itself: SweepLoom never asks for a scan).

use std::io;

use windows_sys::Win32::Foundation::HANDLE;
use windows_sys::Win32::NetworkManagement::WiFi as w;
use windows_sys::core::GUID;

use super::{Event, Mac, Pmf, Security, Ssid, Status, ieee};

/// A wlanapi error code as a result.
pub(super) fn result(err: u32) -> io::Result<()> {
    if err == 0 {
        Ok(())
    } else {
        Err(io::Error::from_raw_os_error(
            i32::try_from(err).unwrap_or(i32::MAX),
        ))
    }
}

fn wide(text: &[u16]) -> String {
    let end = text.iter().position(|c| *c == 0).unwrap_or(text.len());
    String::from_utf16_lossy(&text[..end])
}

/// The bytes of a network name.
pub(super) fn ssid_of(ssid: &w::DOT11_SSID) -> Option<Vec<u8>> {
    let len = usize::try_from(ssid.uSSIDLength).unwrap_or(0).min(32);
    (len > 0).then(|| ssid.ucSSID[..len].to_vec())
}

/// A wlanapi client handle.
pub(super) struct Client(HANDLE);

// SAFETY: wlanapi client handles may be used from any thread.
unsafe impl Send for Client {}
// SAFETY: as above; wlanapi serializes calls on one handle.
unsafe impl Sync for Client {}

impl Client {
    /// Open a client (API version 2).
    pub(super) fn open() -> io::Result<Self> {
        let (mut version, mut handle) = (0u32, std::ptr::null_mut());
        // SAFETY: both out pointers are valid locals.
        let err = unsafe {
            w::WlanOpenHandle(
                w::WLAN_API_VERSION_2_0,
                std::ptr::null(),
                &raw mut version,
                &raw mut handle,
            )
        };
        result(err)?;
        Ok(Self(handle))
    }

    /// The raw handle.
    pub(super) const fn raw(&self) -> HANDLE {
        self.0
    }

    /// The Wi-Fi interfaces: GUID, description and whether it is connected.
    pub(super) fn interfaces(&self) -> Vec<(GUID, String, bool)> {
        let mut list = std::ptr::null_mut();
        // SAFETY: `list` is a valid out pointer; the result is freed below.
        let err = unsafe { w::WlanEnumInterfaces(self.0, std::ptr::null(), &raw mut list) };
        if err != 0 || list.is_null() {
            return Vec::new();
        }
        // SAFETY: wlanapi returned a list of `dwNumberOfItems` entries laid out inline.
        let out = unsafe {
            let count = (*list).dwNumberOfItems as usize;
            let first = (&raw const (*list).InterfaceInfo).cast::<w::WLAN_INTERFACE_INFO>();
            (0..count)
                .map(|i| {
                    let info = &*first.add(i);
                    let up = info.isState == w::wlan_interface_state_connected;
                    (info.InterfaceGuid, wide(&info.strInterfaceDescription), up)
                })
                .collect()
        };
        // SAFETY: `list` came from wlanapi and is freed once.
        unsafe { w::WlanFreeMemory(list.cast()) };
        out
    }

    /// The current connection: name, access point, security and whether it is encrypted.
    /// The current connection: name, access point, algorithm, encrypted and signal quality, or
    /// the wlanapi error code.
    fn current(&self, guid: &GUID) -> Result<(w::DOT11_SSID, [u8; 6], i32, bool, u32), u32> {
        let (mut size, mut data, mut kind) = (0u32, std::ptr::null_mut(), 0);
        let op = w::wlan_intf_opcode_current_connection;
        // SAFETY: all out pointers are valid locals; the result is freed below.
        let err = unsafe {
            w::WlanQueryInterface(
                self.0,
                guid,
                op,
                std::ptr::null(),
                &raw mut size,
                &raw mut data,
                &raw mut kind,
            )
        };
        if err != 0
            || data.is_null()
            || (size as usize) < size_of::<w::WLAN_CONNECTION_ATTRIBUTES>()
        {
            if !data.is_null() {
                // SAFETY: `data` came from wlanapi and is freed once.
                unsafe { w::WlanFreeMemory(data) };
            }
            return Err(if err == 0 { 13 } else { err });
        }
        // SAFETY: for this opcode wlanapi returns WLAN_CONNECTION_ATTRIBUTES (size checked).
        let out = unsafe {
            let attrs = &*data.cast::<w::WLAN_CONNECTION_ATTRIBUTES>();
            let assoc = &attrs.wlanAssociationAttributes;
            let sec = &attrs.wlanSecurityAttributes;
            (
                assoc.dot11Ssid,
                assoc.dot11Bssid,
                sec.dot11AuthAlgorithm,
                sec.bSecurityEnabled != 0,
                assoc.wlanSignalQuality,
            )
        };
        // SAFETY: `data` came from wlanapi and is freed once.
        unsafe { w::WlanFreeMemory(data) };
        Ok(out)
    }

    /// The information elements of one access point from the cached BSS list.
    fn ies(
        &self,
        guid: &GUID,
        ssid: &w::DOT11_SSID,
        bssid: [u8; 6],
        secure: bool,
    ) -> Option<Vec<u8>> {
        let mut list = std::ptr::null_mut();
        let infra = w::dot11_BSS_type_infrastructure;
        // SAFETY: all pointers are valid; the result is freed below.
        let err = unsafe {
            w::WlanGetNetworkBssList(
                self.0,
                guid,
                ssid,
                infra,
                i32::from(secure),
                std::ptr::null(),
                &raw mut list,
            )
        };
        if err != 0 || list.is_null() {
            return None;
        }
        // SAFETY: wlanapi returned `dwNumberOfItems` entries inline; each entry's elements are
        // `ulIeSize` bytes at `ulIeOffset` from the start of that entry, inside the list buffer.
        let out = unsafe {
            let count = (*list).dwNumberOfItems as usize;
            let first = (&raw const (*list).wlanBssEntries).cast::<w::WLAN_BSS_ENTRY>();
            (0..count)
                .map(|i| first.add(i))
                .find(|e| (**e).dot11Bssid == bssid)
                .map(|e| {
                    let at = e.cast::<u8>().add((*e).ulIeOffset as usize);
                    std::slice::from_raw_parts(at, (*e).ulIeSize as usize).to_vec()
                })
        };
        // SAFETY: `list` came from wlanapi and is freed once.
        unsafe { w::WlanFreeMemory(list.cast()) };
        out
    }
}

impl Drop for Client {
    fn drop(&mut self) {
        // SAFETY: the handle is open and closed once; closing waits for running callbacks.
        unsafe { w::WlanCloseHandle(self.0, std::ptr::null()) };
    }
}

/// Security from the authentication algorithm wlanapi reports.
pub(super) const fn security_of(auth: i32, encrypted: bool) -> Security {
    match auth {
        w::DOT11_AUTH_ALGO_80211_OPEN if !encrypted => Security::Open,
        w::DOT11_AUTH_ALGO_80211_OPEN | w::DOT11_AUTH_ALGO_80211_SHARED_KEY => Security::Wep,
        w::DOT11_AUTH_ALGO_WPA | w::DOT11_AUTH_ALGO_WPA_PSK | w::DOT11_AUTH_ALGO_WPA_NONE => {
            Security::WpaTkip
        }
        w::DOT11_AUTH_ALGO_RSNA => Security::Wpa2Enterprise,
        w::DOT11_AUTH_ALGO_RSNA_PSK => Security::Wpa2Personal,
        w::DOT11_AUTH_ALGO_WPA3_ENT_192 | w::DOT11_AUTH_ALGO_WPA3_ENT => Security::Wpa3Enterprise,
        w::DOT11_AUTH_ALGO_WPA3_SAE => Security::Wpa3Personal,
        w::DOT11_AUTH_ALGO_OWE => Security::Owe,
        _ => Security::Unknown,
    }
}

/// The access point's own elements win (they tell transition mode and PMF); wlanapi's algorithm
/// fills in when the cache has no entry.
pub(super) fn merge(auth: Security, ies: Option<&[u8]>) -> (Security, Pmf) {
    match ies.map(ieee::rsn) {
        Some((sec, pmf)) if !matches!(sec, Security::Unknown | Security::Open) => (sec, pmf),
        Some((_, pmf)) => (auth, pmf),
        None => (auth, Pmf::Unknown),
    }
}

/// The full Connected event of a link that just came up, then its signal quality: Windows tells
/// the quality only when it changes, so a stable link would otherwise have none. With location
/// access off (24H2 and later) the query is denied: then once the status that names are hidden.
pub(super) fn connected(client: &Client, guid: &GUID, iface: String) -> Vec<Event> {
    static TOLD: std::sync::atomic::AtomicBool = std::sync::atomic::AtomicBool::new(false);
    let (ssid, bssid, auth, secure, quality) = match client.current(guid) {
        Ok(found) => found,
        Err(5) if !TOLD.swap(true, std::sync::atomic::Ordering::Relaxed) => {
            let why = "Windows location access for desktop apps is off";
            return vec![Event::Status(Status::NamesHidden(why))];
        }
        Err(_) => return Vec::new(),
    };
    let ies = client.ies(guid, &ssid, bssid, secure);
    let (security, pmf) = merge(security_of(auth, secure), ies.as_deref());
    let signal = Event::Signal {
        iface: iface.clone(),
        quality: u8::try_from(quality.min(100)).unwrap_or(100),
    };
    let up = Event::Connected {
        iface,
        ssid: ssid_of(&ssid).map(Ssid),
        bssid: Some(Mac(bssid)).filter(|m| m.0 != [0; 6]),
        security,
        pmf,
    };
    vec![up, signal]
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn algorithms_map_and_the_elements_win() {
        assert_eq!(
            security_of(w::DOT11_AUTH_ALGO_80211_OPEN, false),
            Security::Open
        );
        assert_eq!(
            security_of(w::DOT11_AUTH_ALGO_RSNA_PSK, true),
            Security::Wpa2Personal
        );
        assert_eq!(
            security_of(w::DOT11_AUTH_ALGO_WPA3_SAE, true),
            Security::Wpa3Personal
        );
        assert_eq!(security_of(w::DOT11_AUTH_ALGO_OWE, true), Security::Owe);
        assert_eq!(security_of(77, true), Security::Unknown);
        assert_eq!(
            merge(Security::Wpa2Personal, None),
            (Security::Wpa2Personal, Pmf::Unknown)
        );
        let rsn = super::super::tests_fixtures::ies(b"HomeNet", &[8, 2], 1 << 7);
        assert_eq!(
            merge(Security::Wpa3Personal, Some(&rsn)),
            (Security::Wpa3Transition, Pmf::Capable)
        );
        assert_eq!(wide(&[72, 105, 0, 66]), "Hi");
        let mut ssid = w::DOT11_SSID {
            uSSIDLength: 3,
            ..Default::default()
        };
        ssid.ucSSID[..3].copy_from_slice(b"abc");
        assert_eq!(ssid_of(&ssid), Some(b"abc".to_vec()));
        assert!(result(0).is_ok() && result(5).is_err());
    }
}
