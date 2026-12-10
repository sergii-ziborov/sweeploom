//! Tests of the pure message parsers, with synthesized buffers.

use std::collections::{BTreeMap, BTreeSet};

use super::parse::*;
use crate::DeviceEvent;

const KEY: &str = "\\\\?\\Volume{11111111-2222-3333-4444-555555555555}\\";

#[derive(Default)]
struct Names {
    letters: BTreeMap<char, String>,
    links: BTreeMap<String, String>,
    handles: BTreeMap<usize, String>,
}

impl Resolver for Names {
    fn letter_arrived(&mut self, letter: char) -> Option<String> {
        self.letters.get(&letter).cloned()
    }
    fn letter_removed(&mut self, letter: char) -> Option<String> {
        self.letters.remove(&letter)
    }
    fn link_arrived(&mut self, link: &str) -> Option<String> {
        self.links.get(link).cloned()
    }
    fn link_removed(&mut self, link: &str) -> Option<String> {
        self.links.remove(link)
    }
    fn handle_volume(&self, notify: usize) -> Option<String> {
        self.handles.get(&notify).cloned()
    }
}

fn header_bytes(size: usize, kind: u32) -> Vec<u8> {
    let mut buf = Vec::new();
    buf.extend_from_slice(&u32::try_from(size).unwrap().to_le_bytes());
    buf.extend_from_slice(&kind.to_le_bytes());
    buf.extend_from_slice(&0u32.to_le_bytes());
    buf
}

fn guid_bytes(value: u128) -> Vec<u8> {
    let mut buf = Vec::new();
    buf.extend_from_slice(&u32::try_from(value >> 96).unwrap().to_le_bytes());
    buf.extend_from_slice(&u16::try_from((value >> 80) & 0xffff).unwrap().to_le_bytes());
    buf.extend_from_slice(&u16::try_from((value >> 64) & 0xffff).unwrap().to_le_bytes());
    buf.extend_from_slice(
        &u64::try_from(value & u128::from(u64::MAX))
            .unwrap()
            .to_be_bytes(),
    );
    buf
}

fn volume_buf(mask: u32, flags: u16) -> Vec<u8> {
    let mut buf = header_bytes(20, TYPE_VOLUME);
    buf.extend_from_slice(&mask.to_le_bytes());
    buf.extend_from_slice(&flags.to_le_bytes());
    buf.extend_from_slice(&[0, 0]);
    buf
}

fn interface_buf(link: &str) -> Vec<u8> {
    let mut buf = header_bytes(0, TYPE_INTERFACE);
    buf.extend(guid_bytes(0x53f5630d_b6bf_11d0_94f2_00a0c91efb8b));
    for unit in link.encode_utf16().chain([0]) {
        buf.extend_from_slice(&unit.to_le_bytes());
    }
    buf
}

fn handle_buf(notify: usize, event: u128) -> Vec<u8> {
    let mut buf = header_bytes(0, TYPE_HANDLE);
    buf.resize(12usize.next_multiple_of(align_of::<usize>()), 0);
    buf.extend_from_slice(&0usize.to_le_bytes());
    buf.extend_from_slice(&notify.to_le_bytes());
    buf.extend(guid_bytes(event));
    buf.extend_from_slice(&[0; 8]);
    buf
}

fn setting_buf(guid: u128, value: u32) -> Vec<u8> {
    let mut buf = guid_bytes(guid);
    buf.extend_from_slice(&4u32.to_le_bytes());
    buf.extend_from_slice(&value.to_le_bytes());
    buf
}

#[test]
fn unit_masks_become_letters() {
    assert_eq!(mask_letters(0b101), vec!['A', 'C']);
    assert_eq!(mask_letters(1 << 25), vec!['Z']);
    assert!(mask_letters(0).is_empty());
    assert_eq!(volume_mask(&volume_buf(1 << 4, 1)), Some((1 << 4, true)));
    assert_eq!(volume_mask(&volume_buf(1 << 4, 0)), Some((1 << 4, false)));
    assert_eq!(volume_mask(&[0; 8]), None, "a short buffer is refused");
}

#[test]
fn guids_round_trip_through_memory_order() {
    let value = 0xd07433c1_a98e_11d2_917a_00a0c9068ff3;
    assert_eq!(guid_u128(&guid_bytes(value)), Some(value));
    assert_eq!(guid_u128(&[0; 15]), None);
}

#[test]
fn a_volume_removal_without_the_media_flag_is_a_removal() {
    let mut names = Names::default();
    names.letters.insert('E', KEY.to_owned());
    let events = translate(REMOVE_COMPLETE, &volume_buf(1 << 4, 0), &mut names);
    assert_eq!(events, vec![DeviceEvent::Removed(KEY.into())]);
    assert!(names.letters.is_empty(), "the cached letter is forgotten");
}

#[test]
fn a_volume_removal_with_the_media_flag_is_a_media_removal() {
    let mut names = Names::default();
    names.letters.insert('F', KEY.to_owned());
    let events = translate(REMOVE_COMPLETE, &volume_buf(1 << 5, 1), &mut names);
    assert_eq!(events, vec![DeviceEvent::MediaRemoved(KEY.into())]);
}

#[test]
fn a_letter_that_was_never_cached_gives_no_event() {
    let mut names = Names::default();
    assert!(translate(REMOVE_COMPLETE, &volume_buf(1 << 6, 0), &mut names).is_empty());
    assert!(translate(ARRIVAL, &volume_buf(1 << 6, 0), &mut names).is_empty());
}

#[test]
fn an_interface_name_is_read_up_to_its_terminator() {
    let link = "\\\\?\\STORAGE#Volume#{11111111-2222-3333-4444-555555555555}#0#{53f5630d}";
    let (class, name) = interface(&interface_buf(link)).unwrap();
    assert_eq!(class, 0x53f5630d_b6bf_11d0_94f2_00a0c91efb8b);
    assert_eq!(name, link);
    let mut names = Names::default();
    names.links.insert(link.to_owned(), KEY.to_owned());
    assert_eq!(
        translate(ARRIVAL, &interface_buf(link), &mut names),
        vec![DeviceEvent::Arrived(KEY.into())]
    );
    assert_eq!(
        translate(REMOVE_COMPLETE, &interface_buf(link), &mut names),
        vec![DeviceEvent::Removed(KEY.into())]
    );
}

#[test]
fn handle_messages_map_to_the_volume_events() {
    let mut names = Names::default();
    names.handles.insert(0x77, KEY.to_owned());
    let mut plain = |wparam| translate(wparam, &handle_buf(0x77, 0), &mut names);
    assert_eq!(
        plain(QUERY_REMOVE),
        vec![DeviceEvent::QueryRemove(KEY.into())]
    );
    assert_eq!(
        plain(QUERY_REMOVE_FAILED),
        vec![DeviceEvent::RemoveFailed(KEY.into())]
    );
    assert_eq!(
        plain(REMOVE_COMPLETE),
        vec![DeviceEvent::Removed(KEY.into())]
    );
    let mut custom = |event| translate(CUSTOM_EVENT, &handle_buf(0x77, event), &mut names);
    assert_eq!(
        custom(GUID_MEDIA_REMOVAL),
        vec![DeviceEvent::MediaRemoved(KEY.into())]
    );
    assert_eq!(
        custom(GUID_VOLUME_LOCK),
        vec![DeviceEvent::VolumeLock(KEY.into())]
    );
    assert_eq!(
        custom(GUID_VOLUME_UNLOCK),
        vec![DeviceEvent::VolumeUnlock(KEY.into())]
    );
    assert_eq!(
        custom(GUID_VOLUME_LOCK_FAILED),
        vec![DeviceEvent::VolumeUnlock(KEY.into())]
    );
    assert!(
        custom(0x1234).is_empty(),
        "an unknown custom event is dropped"
    );
    assert!(translate(QUERY_REMOVE, &handle_buf(0x99, 0), &mut names).is_empty());
}

#[test]
fn power_and_session_messages() {
    assert_eq!(power_event(0x4, &[]), Some(DeviceEvent::Suspend));
    assert_eq!(power_event(0x7, &[]), Some(DeviceEvent::Resume));
    assert_eq!(power_event(0x12, &[]), Some(DeviceEvent::Resume));
    let display = |value| power_event(0x8013, &setting_buf(GUID_DISPLAY_STATE, value));
    assert_eq!(display(0), Some(DeviceEvent::DisplayOff));
    assert_eq!(display(1), Some(DeviceEvent::DisplayOn));
    assert_eq!(display(2), None, "dimmed is neither");
    assert_eq!(power_event(0x8013, &setting_buf(1, 1)), None);
    assert_eq!(power_event(0x8013, &[0; 4]), None);
    assert_eq!(session_event(7), Some(DeviceEvent::SessionLocked));
    assert_eq!(session_event(8), Some(DeviceEvent::SessionUnlocked));
    assert_eq!(session_event(5), None);
}

#[test]
fn set_diffs_find_added_and_removed_volumes() {
    let old: BTreeSet<String> = ["a", "b"].iter().map(|s| (*s).to_owned()).collect();
    let now = ["b".to_owned(), "c".to_owned()];
    assert_eq!(diff_sets(&old, &now), (vec!["c".into()], vec!["a".into()]));
}

#[cfg(windows)]
#[test]
fn the_constants_match_windows_sys_and_the_handle_layout_matches_the_struct() {
    use windows_sys::Win32::UI::WindowsAndMessaging as w;
    let g = |guid: windows_sys::core::GUID| {
        u128::from(guid.data1) << 96
            | u128::from(guid.data2) << 80
            | u128::from(guid.data3) << 64
            | u128::from(u64::from_be_bytes(guid.data4))
    };
    assert_eq!(GUID_MEDIA_REMOVAL, g(w::GUID_IO_MEDIA_REMOVAL));
    assert_eq!(GUID_VOLUME_LOCK, g(w::GUID_IO_VOLUME_LOCK));
    assert_eq!(GUID_VOLUME_LOCK_FAILED, g(w::GUID_IO_VOLUME_LOCK_FAILED));
    let notify_at = std::mem::offset_of!(w::DEV_BROADCAST_HANDLE, dbch_hdevnotify);
    let guid_at = std::mem::offset_of!(w::DEV_BROADCAST_HANDLE, dbch_eventguid);
    assert_eq!(notify_at + size_of::<usize>(), guid_at);
    let buf = handle_buf(0x1234, GUID_MEDIA_REMOVAL);
    assert_eq!(
        usize::from_le_bytes(
            buf[notify_at..notify_at + size_of::<usize>()]
                .try_into()
                .unwrap()
        ),
        0x1234
    );
    assert_eq!(w::DBT_DEVTYP_VOLUME, TYPE_VOLUME);
    assert_eq!(w::DBT_DEVTYP_HANDLE, TYPE_HANDLE);
    assert_eq!(w::DBT_DEVTYP_DEVICEINTERFACE, TYPE_INTERFACE);
    assert_eq!(w::DBT_CUSTOMEVENT, CUSTOM_EVENT);
}
