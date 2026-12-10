//! Windows: the state of the window thread (thread local) and what the messages do to it.

use std::cell::RefCell;
use std::collections::{BTreeMap, BTreeSet, HashMap};
use std::sync::{Arc, Mutex, PoisonError};

use windows_sys::Win32::Foundation::HWND;

use crate::win_list::present_volumes;
use crate::win_notify::{self, HandleReg, Live, Notify};
use crate::win_volume::{guid_of_link, guid_of_mount};
use crate::{DeviceEvent, parse};

pub(crate) type Sink = Arc<dyn Fn(DeviceEvent) + Send + Sync>;
pub(crate) type Wanted = Arc<Mutex<Vec<String>>>;

pub(crate) struct State {
    sink: Sink,
    wanted: Wanted,
    live: Live,
    regs: HashMap<String, HandleReg>,
    letters: BTreeMap<char, String>,
    links: HashMap<String, String>,
    known: BTreeSet<String>,
}

thread_local! {
    // The initializer is already `const`; clippy 1.97 reports it anyway for a state with `Drop`.
    #[allow(clippy::missing_const_for_thread_local)]
    static STATE: RefCell<Option<State>> = const { RefCell::new(None) };
}

/// Install the state of this thread.
pub(crate) fn install(sink: Sink, wanted: Wanted, live: Live) {
    STATE.with(|cell| {
        *cell.borrow_mut() = Some(State {
            sink,
            wanted,
            live,
            regs: HashMap::new(),
            letters: BTreeMap::new(),
            links: HashMap::new(),
            known: present_volumes().unwrap_or_default().into_iter().collect(),
        });
    });
}

/// Drop the state of this thread.
pub(crate) fn remove() {
    STATE.with(|cell| cell.borrow_mut().take());
}

/// Run `f` on the state, then hand its events to the sink with the state released (so a sink
/// that calls back cannot hit a borrow). A panicking sink is contained.
pub(crate) fn dispatch(f: impl FnOnce(&mut State) -> Vec<DeviceEvent>) {
    let (sink, events) = STATE.with(|cell| {
        let mut state = cell.borrow_mut();
        state
            .as_mut()
            .map_or_else(|| (None, Vec::new()), |s| (Some(Arc::clone(&s.sink)), f(s)))
    });
    if let Some(sink) = sink {
        for event in events {
            let _ = std::panic::catch_unwind(std::panic::AssertUnwindSafe(|| sink(event)));
        }
    }
}

/// `WM_DEVICECHANGE`: translate, then keep the handle registrations in step.
pub(crate) fn device_change(
    state: &mut State,
    hwnd: HWND,
    wparam: u32,
    bytes: &[u8],
) -> Vec<DeviceEvent> {
    let events = parse::translate(wparam, bytes, state);
    for event in &events {
        match event {
            DeviceEvent::QueryRemove(guid) | DeviceEvent::VolumeLock(guid) => {
                close_handle(state, guid);
            }
            DeviceEvent::Removed(guid) => {
                close_handle(state, guid);
                state.known.remove(guid);
            }
            DeviceEvent::RemoveFailed(guid) | DeviceEvent::VolumeUnlock(guid) => {
                reopen_handle(state, hwnd, guid);
            }
            _ => {}
        }
    }
    events
}

fn wanted_now(state: &State) -> Vec<String> {
    state
        .wanted
        .lock()
        .unwrap_or_else(PoisonError::into_inner)
        .clone()
}

fn close_handle(state: &mut State, guid: &str) {
    if let Some(reg) = state.regs.remove(guid) {
        win_notify::unregister_handle(reg);
    }
}

fn reopen_handle(state: &mut State, hwnd: HWND, guid: &str) {
    if !state.regs.contains_key(guid)
        && wanted_now(state).iter().any(|wanted| wanted == guid)
        && let Some(reg) = win_notify::register_handle(hwnd, guid)
    {
        state.regs.insert(guid.to_owned(), reg);
    }
}

/// The wanted set changed: close what is no longer wanted, open what is new.
pub(crate) fn sync_handles(state: &mut State, hwnd: HWND) {
    let wanted = wanted_now(state);
    let stale: Vec<String> = state
        .regs
        .keys()
        .filter(|guid| !wanted.contains(guid))
        .cloned()
        .collect();
    for guid in stale {
        close_handle(state, &guid);
    }
    for guid in &wanted {
        reopen_handle(state, hwnd, guid);
    }
}

/// Undo every registration (the window is being destroyed).
pub(crate) fn shutdown(hwnd: HWND) {
    STATE.with(|cell| {
        if let Some(state) = cell.borrow_mut().as_mut() {
            for (_, reg) in state.regs.drain() {
                win_notify::unregister_handle(reg);
            }
            win_notify::unregister_all(hwnd, &mut state.live);
        }
    });
}

impl parse::Resolver for State {
    fn letter_arrived(&mut self, letter: char) -> Option<String> {
        let guid = guid_of_mount(&format!("{letter}:\\"))?;
        self.letters.insert(letter, guid.clone());
        self.known.insert(guid.clone());
        Some(guid)
    }

    fn letter_removed(&mut self, letter: char) -> Option<String> {
        self.letters.remove(&letter)
    }

    fn link_arrived(&mut self, link: &str) -> Option<String> {
        let guid = guid_of_link(link).or_else(|| self.diff_added())?;
        self.links.insert(link.to_ascii_lowercase(), guid.clone());
        self.known.insert(guid.clone());
        Some(guid)
    }

    fn link_removed(&mut self, link: &str) -> Option<String> {
        self.links
            .remove(&link.to_ascii_lowercase())
            .or_else(|| self.diff_removed())
    }

    fn handle_volume(&self, notify: usize) -> Option<String> {
        self.regs
            .iter()
            .find(|(_, reg)| reg.notify == Notify(notify))
            .map(|(guid, _)| guid.clone())
    }
}

impl State {
    /// Fallback for an arrival that could not be mapped: re-list present volumes and diff.
    fn diff_added(&mut self) -> Option<String> {
        let now = present_volumes().ok()?;
        let (added, _) = parse::diff_sets(&self.known, &now);
        self.known = now.into_iter().collect();
        added.into_iter().next()
    }

    /// Fallback for a removal that could not be mapped: re-list present volumes and diff.
    fn diff_removed(&mut self) -> Option<String> {
        let now = present_volumes().ok()?;
        let (_, removed) = parse::diff_sets(&self.known, &now);
        self.known = now.into_iter().collect();
        removed.into_iter().next()
    }
}
