//! Pure parsing of device-change, session and power messages into [`DeviceEvent`]s.
//!
//! Everything here works on byte slices and a [`Resolver`], so it is tested on every OS with
//! synthesized buffers. The Windows window procedure only copies the message buffer and calls
//! [`translate`].

use std::collections::BTreeSet;

use crate::DeviceEvent;

/// `DBT_DEVICEARRIVAL`.
pub(crate) const ARRIVAL: u32 = 0x8000;
/// `DBT_DEVICEQUERYREMOVE`.
pub(crate) const QUERY_REMOVE: u32 = 0x8001;
/// `DBT_DEVICEQUERYREMOVEFAILED`.
pub(crate) const QUERY_REMOVE_FAILED: u32 = 0x8002;
/// `DBT_DEVICEREMOVECOMPLETE`.
pub(crate) const REMOVE_COMPLETE: u32 = 0x8004;
/// `DBT_CUSTOMEVENT`.
pub(crate) const CUSTOM_EVENT: u32 = 0x8006;
/// `DBT_DEVTYP_VOLUME`.
pub(crate) const TYPE_VOLUME: u32 = 2;
/// `DBT_DEVTYP_DEVICEINTERFACE`.
pub(crate) const TYPE_INTERFACE: u32 = 5;
/// `DBT_DEVTYP_HANDLE`.
pub(crate) const TYPE_HANDLE: u32 = 6;
/// `DBTF_MEDIA`: the medium changed, the drive stays.
pub(crate) const FLAG_MEDIA: u32 = 1;

/// `GUID_IO_MEDIA_REMOVAL`.
pub(crate) const GUID_MEDIA_REMOVAL: u128 = 0xd07433c1_a98e_11d2_917a_00a0c9068ff3;
/// `GUID_IO_VOLUME_LOCK`.
pub(crate) const GUID_VOLUME_LOCK: u128 = 0x50708874_c9af_11d1_8fef_00a0c9a06d32;
/// `GUID_IO_VOLUME_LOCK_FAILED`.
pub(crate) const GUID_VOLUME_LOCK_FAILED: u128 = 0xae2eed10_0ba8_11d2_8ffb_00a0c9a06d32;
/// `GUID_IO_VOLUME_UNLOCK`.
pub(crate) const GUID_VOLUME_UNLOCK: u128 = 0x9a8c3d68_d0cb_11d1_8fef_00a0c9a06d32;
/// `GUID_CONSOLE_DISPLAY_STATE`.
pub(crate) const GUID_DISPLAY_STATE: u128 = 0x6fe69556_704a_47a0_8f24_c28d936fda47;

/// `WM_POWERBROADCAST` values.
const PBT_SUSPEND: u32 = 0x4;
const PBT_RESUME_SUSPEND: u32 = 0x7;
const PBT_RESUME_AUTOMATIC: u32 = 0x12;
const PBT_POWER_SETTING: u32 = 0x8013;
/// `WM_WTSSESSION_CHANGE` values.
const WTS_LOCK: u32 = 7;
const WTS_UNLOCK: u32 = 8;

/// Where the cached letter and symbolic-link maps live (the window state; fakes in tests).
pub(crate) trait Resolver {
    /// A drive letter appeared: its volume GUID path, remembered for later removal.
    fn letter_arrived(&mut self, letter: char) -> Option<String>;
    /// A drive letter went away: the remembered GUID path (the mount point is already gone).
    fn letter_removed(&mut self, letter: char) -> Option<String>;
    /// A volume interface appeared: its GUID path, remembered.
    fn link_arrived(&mut self, link: &str) -> Option<String>;
    /// A volume interface went away: the remembered GUID path.
    fn link_removed(&mut self, link: &str) -> Option<String>;
    /// The volume a handle registration belongs to.
    fn handle_volume(&self, notify: usize) -> Option<String>;
}

fn u32_at(buf: &[u8], at: usize) -> Option<u32> {
    let bytes = buf.get(at..at.checked_add(4)?)?;
    Some(u32::from_le_bytes(bytes.try_into().ok()?))
}

fn usize_at(buf: &[u8], at: usize) -> Option<usize> {
    const N: usize = size_of::<usize>();
    let bytes: [u8; N] = buf.get(at..at.checked_add(N)?)?.try_into().ok()?;
    Some(usize::from_le_bytes(bytes))
}

/// A GUID in memory order (`Data1` little endian, `Data2`, `Data3`, then 8 bytes) as the
/// `from_u128` value `windows-sys` uses.
pub(crate) fn guid_u128(bytes: &[u8]) -> Option<u128> {
    let raw: [u8; 16] = bytes.get(..16)?.try_into().ok()?;
    let d1 = u128::from(u32::from_le_bytes(raw[0..4].try_into().ok()?));
    let d2 = u128::from(u16::from_le_bytes(raw[4..6].try_into().ok()?));
    let d3 = u128::from(u16::from_le_bytes(raw[6..8].try_into().ok()?));
    let tail = u128::from(u64::from_be_bytes(raw[8..16].try_into().ok()?));
    Some(d1 << 96 | d2 << 80 | d3 << 64 | tail)
}

/// `(size, device type)` of a `DEV_BROADCAST_HDR`.
pub(crate) fn header(buf: &[u8]) -> Option<(u32, u32)> {
    Some((u32_at(buf, 0)?, u32_at(buf, 4)?))
}

/// `DEV_BROADCAST_VOLUME`: the unit mask and whether the medium (not the drive) changed.
pub(crate) fn volume_mask(buf: &[u8]) -> Option<(u32, bool)> {
    let mask = u32_at(buf, 12)?;
    let flags = u32::from(u16::from_le_bytes(buf.get(16..18)?.try_into().ok()?));
    Some((mask, flags & FLAG_MEDIA != 0))
}

/// Drive letters named by a unit mask (bit 0 is A).
pub(crate) fn mask_letters(mask: u32) -> Vec<char> {
    (0..26u8)
        .filter(|bit| mask & (1 << bit) != 0)
        .map(|bit| char::from(b'A' + bit))
        .collect()
}

/// `DEV_BROADCAST_DEVICEINTERFACE_W`: the class GUID and the symbolic link name.
pub(crate) fn interface(buf: &[u8]) -> Option<(u128, String)> {
    let class = guid_u128(buf.get(12..28)?)?;
    let units: Vec<u16> = buf
        .get(28..)?
        .as_chunks::<2>()
        .0
        .iter()
        .map(|pair| u16::from_le_bytes([pair[0], pair[1]]))
        .take_while(|unit| *unit != 0)
        .collect();
    Some((class, String::from_utf16_lossy(&units)))
}

/// `DEV_BROADCAST_HANDLE`: the notification handle and the event GUID (zero for plain events).
pub(crate) fn handle_msg(buf: &[u8]) -> Option<(usize, u128)> {
    const PTR: usize = size_of::<usize>();
    let handle_at = 12usize.next_multiple_of(align_of::<usize>());
    let notify_at = handle_at + PTR;
    let guid_at = notify_at + PTR;
    Some((
        usize_at(buf, notify_at)?,
        guid_u128(buf.get(guid_at..guid_at + 16)?)?,
    ))
}

/// `POWERBROADCAST_SETTING`: the setting GUID and its 32-bit value.
pub(crate) fn power_setting(buf: &[u8]) -> Option<(u128, u32)> {
    let guid = guid_u128(buf.get(..16)?)?;
    (u32_at(buf, 16)? >= 4).then_some(())?;
    Some((guid, u32_at(buf, 20)?))
}

/// Translate one `WM_DEVICECHANGE` (`wparam`, buffer behind `lparam`) into events.
pub(crate) fn translate(wparam: u32, buf: &[u8], names: &mut dyn Resolver) -> Vec<DeviceEvent> {
    let Some((_, kind)) = header(buf) else {
        return Vec::new();
    };
    match kind {
        TYPE_VOLUME => volume_events(wparam, buf, names),
        TYPE_INTERFACE => interface_events(wparam, buf, names),
        TYPE_HANDLE => handle_events(wparam, buf, names),
        _ => Vec::new(),
    }
}

fn volume_events(wparam: u32, buf: &[u8], names: &mut dyn Resolver) -> Vec<DeviceEvent> {
    let Some((mask, media)) = volume_mask(buf) else {
        return Vec::new();
    };
    let mut out = Vec::new();
    for letter in mask_letters(mask) {
        match wparam {
            ARRIVAL => out.extend(names.letter_arrived(letter).map(DeviceEvent::Arrived)),
            REMOVE_COMPLETE => {
                out.extend(names.letter_removed(letter).map(|guid| {
                    if media {
                        DeviceEvent::MediaRemoved(guid)
                    } else {
                        DeviceEvent::Removed(guid)
                    }
                }));
            }
            _ => {}
        }
    }
    out
}

fn interface_events(wparam: u32, buf: &[u8], names: &mut dyn Resolver) -> Vec<DeviceEvent> {
    let Some((_, link)) = interface(buf) else {
        return Vec::new();
    };
    match wparam {
        ARRIVAL => names.link_arrived(&link).map(DeviceEvent::Arrived),
        REMOVE_COMPLETE => names.link_removed(&link).map(DeviceEvent::Removed),
        _ => None,
    }
    .into_iter()
    .collect()
}

fn handle_events(wparam: u32, buf: &[u8], names: &mut dyn Resolver) -> Vec<DeviceEvent> {
    let Some((notify, event)) = handle_msg(buf) else {
        return Vec::new();
    };
    let Some(guid) = names.handle_volume(notify) else {
        return Vec::new();
    };
    let one = match (wparam, event) {
        (QUERY_REMOVE, _) => DeviceEvent::QueryRemove(guid),
        (QUERY_REMOVE_FAILED, _) => DeviceEvent::RemoveFailed(guid),
        (REMOVE_COMPLETE, _) => DeviceEvent::Removed(guid),
        (CUSTOM_EVENT, GUID_MEDIA_REMOVAL) => DeviceEvent::MediaRemoved(guid),
        (CUSTOM_EVENT, GUID_VOLUME_LOCK) => DeviceEvent::VolumeLock(guid),
        (CUSTOM_EVENT, GUID_VOLUME_UNLOCK | GUID_VOLUME_LOCK_FAILED) => {
            DeviceEvent::VolumeUnlock(guid)
        }
        _ => return Vec::new(),
    };
    vec![one]
}

/// A `WM_POWERBROADCAST` (`wparam`, buffer behind `lparam`) as an event, if it is one we use.
pub(crate) fn power_event(wparam: u32, buf: &[u8]) -> Option<DeviceEvent> {
    match wparam {
        PBT_SUSPEND => Some(DeviceEvent::Suspend),
        PBT_RESUME_SUSPEND | PBT_RESUME_AUTOMATIC => Some(DeviceEvent::Resume),
        PBT_POWER_SETTING => match power_setting(buf)? {
            (GUID_DISPLAY_STATE, 0) => Some(DeviceEvent::DisplayOff),
            (GUID_DISPLAY_STATE, 1) => Some(DeviceEvent::DisplayOn),
            _ => None,
        },
        _ => None,
    }
}

/// A `WM_WTSSESSION_CHANGE` as an event: lock and unlock only.
pub(crate) fn session_event(wparam: u32) -> Option<DeviceEvent> {
    match wparam {
        WTS_LOCK => Some(DeviceEvent::SessionLocked),
        WTS_UNLOCK => Some(DeviceEvent::SessionUnlocked),
        _ => None,
    }
}

/// Volumes added and removed between two lists of GUID paths (the fallback for removals the
/// window could not map). `(added, removed)`, both sorted.
pub(crate) fn diff_sets(old: &BTreeSet<String>, now: &[String]) -> (Vec<String>, Vec<String>) {
    let now_set: BTreeSet<&String> = now.iter().collect();
    let added = now_set
        .iter()
        .filter(|guid| !old.contains(**guid))
        .map(|guid| (*guid).clone())
        .collect();
    let removed = old
        .iter()
        .filter(|guid| !now_set.contains(guid))
        .cloned()
        .collect();
    (added, removed)
}
