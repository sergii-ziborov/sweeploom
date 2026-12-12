//! Browser tab names through UI Automation (`IUIAutomation`), read-only.
//!
//! windows-sys has the constants and the GUIDs but no COM method tables, so the
//! few methods used here are called through the interface's table by slot.
//! Slots come from `UIAutomationClient.h`.
//!
//! The walk is narrow on purpose. It finds the tab strip (the first `Tab`
//! control under the browser window), then reads the names and the selected
//! state of the `TabItem` elements below it. It never asks for page content,
//! values, URLs or any pattern other than the selection flag.

use std::ffi::c_void;
use std::mem::{transmute_copy, zeroed};
use std::ptr::{null, null_mut};

use windows_sys::Win32::Foundation::{HWND, SysFreeString, SysStringLen};
use windows_sys::Win32::System::Com::{
    CLSCTX_INPROC_SERVER, COINIT_MULTITHREADED, CoCreateInstance, CoInitializeEx, CoUninitialize,
};
use windows_sys::Win32::System::Variant::{VARIANT, VT_BOOL, VT_I4, VariantClear};
use windows_sys::Win32::UI::Accessibility::{
    CUIAutomation, TreeScope_Descendants, UIA_ControlTypePropertyId,
    UIA_SelectionItemIsSelectedPropertyId, UIA_TabControlTypeId, UIA_TabItemControlTypeId,
};
use windows_sys::core::{BSTR, GUID, HRESULT};

use super::{OpenTab, TabRead, Target, clean_tab_title, is_private_title};

/// `IID_IUIAutomation`.
const IID_IUIAUTOMATION: GUID = GUID::from_u128(0x30cbe57d_d9d0_452a_ab13_7ac5ac4825ee);
/// `RPC_E_CHANGED_MODE`: the thread already has a COM apartment of another kind.
const CHANGED_MODE: HRESULT = 0x8001_0106_u32 as HRESULT;
/// Most tabs kept per window.
const MAX_TABS: i32 = 300;

/// Vtable slots. Every COM interface starts with `QueryInterface`, `AddRef`
/// and `Release`.
const RELEASE: usize = 2;
const UIA_ELEMENT_FROM_HANDLE: usize = 6;
const UIA_CREATE_PROPERTY_CONDITION: usize = 23;
const EL_FIND_FIRST: usize = 5;
const EL_FIND_ALL: usize = 6;
const EL_GET_PROPERTY: usize = 10;
const EL_CURRENT_NAME: usize = 23;
const ARRAY_LENGTH: usize = 3;
const ARRAY_GET: usize = 4;

/// Address of method `slot` in the table of COM object `object`.
///
/// # Safety
/// `object` must be a live COM interface pointer and `F` the exact signature of
/// the method at `slot`.
unsafe fn method<F: Copy>(object: *mut c_void, slot: usize) -> F {
    // SAFETY: a COM object starts with a pointer to its method table.
    unsafe {
        let table = *(object as *const *const usize);
        transmute_copy(&*table.add(slot))
    }
}

/// An owned COM interface pointer, released on drop.
struct Obj(*mut c_void);

impl Drop for Obj {
    fn drop(&mut self) {
        type Release = unsafe extern "system" fn(*mut c_void) -> u32;
        // SAFETY: `self.0` is a live interface pointer we own one reference to.
        unsafe { method::<Release>(self.0, RELEASE)(self.0) };
    }
}

/// One COM apartment for the thread, left again on drop.
struct Apartment {
    uninit: bool,
}

impl Apartment {
    fn enter() -> Option<Self> {
        // SAFETY: plain initialisation of the calling thread.
        let hr = unsafe { CoInitializeEx(null(), COINIT_MULTITHREADED as u32) };
        if hr >= 0 {
            Some(Self { uninit: true })
        } else if hr == CHANGED_MODE {
            Some(Self { uninit: false })
        } else {
            None
        }
    }
}

impl Drop for Apartment {
    fn drop(&mut self) {
        if self.uninit {
            // SAFETY: balances the successful `CoInitializeEx` above.
            unsafe { CoUninitialize() };
        }
    }
}

/// Take the pointer a method wrote, or `None` when it failed or wrote null.
fn taken(hr: HRESULT, out: *mut c_void) -> Option<Obj> {
    (hr >= 0 && !out.is_null()).then_some(Obj(out))
}

fn create_automation() -> Option<Obj> {
    let mut out: *mut c_void = null_mut();
    // SAFETY: the out pointer is valid for one interface pointer.
    let hr = unsafe {
        CoCreateInstance(
            &CUIAutomation,
            null_mut(),
            CLSCTX_INPROC_SERVER,
            &IID_IUIAUTOMATION,
            &mut out,
        )
    };
    taken(hr, out)
}

fn element_from_handle(automation: &Obj, hwnd: isize) -> Option<Obj> {
    type Call = unsafe extern "system" fn(*mut c_void, HWND, *mut *mut c_void) -> HRESULT;
    let mut out = null_mut();
    // SAFETY: slot 6 of IUIAutomation is `ElementFromHandle(HWND, IUIAutomationElement**)`.
    let hr = unsafe {
        method::<Call>(automation.0, UIA_ELEMENT_FROM_HANDLE)(automation.0, hwnd as HWND, &mut out)
    };
    taken(hr, out)
}

/// Condition `ControlType == control_type`.
fn control_type_is(automation: &Obj, control_type: i32) -> Option<Obj> {
    type Call = unsafe extern "system" fn(*mut c_void, i32, VARIANT, *mut *mut c_void) -> HRESULT;
    // SAFETY: a zeroed VARIANT is VT_EMPTY; the two fields set make it a VT_I4.
    let value = unsafe {
        let mut value: VARIANT = zeroed();
        value.Anonymous.Anonymous.vt = VT_I4;
        value.Anonymous.Anonymous.Anonymous.lVal = control_type;
        value
    };
    let mut out = null_mut();
    // SAFETY: slot 23 is `CreatePropertyCondition(PROPERTYID, VARIANT, IUIAutomationCondition**)`.
    let hr = unsafe {
        method::<Call>(automation.0, UIA_CREATE_PROPERTY_CONDITION)(
            automation.0,
            UIA_ControlTypePropertyId,
            value,
            &mut out,
        )
    };
    taken(hr, out)
}

/// `FindFirst` (`slot` 5) or `FindAll` (`slot` 6) of an element.
fn find(element: &Obj, slot: usize, scope: i32, condition: &Obj) -> Option<Obj> {
    type Call =
        unsafe extern "system" fn(*mut c_void, i32, *mut c_void, *mut *mut c_void) -> HRESULT;
    let mut out = null_mut();
    // SAFETY: both slots take (TreeScope, IUIAutomationCondition*, out pointer).
    let hr = unsafe { method::<Call>(element.0, slot)(element.0, scope, condition.0, &mut out) };
    taken(hr, out)
}

fn array_len(array: &Obj) -> i32 {
    type Call = unsafe extern "system" fn(*mut c_void, *mut i32) -> HRESULT;
    let mut length = 0;
    // SAFETY: slot 3 of IUIAutomationElementArray is `get_Length(int*)`.
    let hr = unsafe { method::<Call>(array.0, ARRAY_LENGTH)(array.0, &mut length) };
    if hr >= 0 {
        length.clamp(0, MAX_TABS)
    } else {
        0
    }
}

fn array_get(array: &Obj, index: i32) -> Option<Obj> {
    type Call = unsafe extern "system" fn(*mut c_void, i32, *mut *mut c_void) -> HRESULT;
    let mut out = null_mut();
    // SAFETY: slot 4 of IUIAutomationElementArray is `GetElement(int, element**)`.
    let hr = unsafe { method::<Call>(array.0, ARRAY_GET)(array.0, index, &mut out) };
    taken(hr, out)
}

fn name_of(element: &Obj) -> Option<String> {
    type Call = unsafe extern "system" fn(*mut c_void, *mut BSTR) -> HRESULT;
    let mut name: BSTR = null();
    // SAFETY: slot 23 of IUIAutomationElement is `get_CurrentName(BSTR*)`.
    let hr = unsafe { method::<Call>(element.0, EL_CURRENT_NAME)(element.0, &mut name) };
    if hr < 0 || name.is_null() {
        return None;
    }
    // SAFETY: a BSTR is a length-prefixed UTF-16 buffer we own until freed.
    let text = unsafe {
        let length = SysStringLen(name) as usize;
        let text = String::from_utf16_lossy(std::slice::from_raw_parts(name, length));
        SysFreeString(name);
        text
    };
    Some(text)
}

/// The selection flag of a tab, the only property other than the name that is read.
fn is_selected(element: &Obj) -> bool {
    type Call = unsafe extern "system" fn(*mut c_void, i32, *mut VARIANT) -> HRESULT;
    // SAFETY: slot 10 is `GetCurrentPropertyValue(PROPERTYID, VARIANT*)`; the
    // result is read by its type tag and cleared.
    unsafe {
        let mut value: VARIANT = zeroed();
        let hr = method::<Call>(element.0, EL_GET_PROPERTY)(
            element.0,
            UIA_SelectionItemIsSelectedPropertyId,
            &mut value,
        );
        let selected = hr >= 0
            && value.Anonymous.Anonymous.vt == VT_BOOL
            && value.Anonymous.Anonymous.Anonymous.boolVal != 0;
        VariantClear(&mut value);
        selected
    }
}

/// What one browser window gave.
enum Strip {
    /// A private window: its accessible title says so. Nothing else is read.
    Private,
    /// The tabs of the window.
    Tabs(Vec<OpenTab>),
    /// No readable tab strip.
    Unreadable,
}

/// Tabs of one browser window.
///
/// Chromium puts "(Incognito)" only in the accessible title of the window, not
/// in its window text, so the name is checked here before any tab is read.
fn window_tabs(automation: &Obj, window_number: usize, target: &Target) -> Strip {
    let Some(window) = element_from_handle(automation, target.hwnd) else {
        return Strip::Unreadable;
    };
    if name_of(&window).is_some_and(|name| is_private_title(&name)) {
        return Strip::Private;
    }
    match strip_tabs(automation, &window, window_number, target.pid) {
        Some(tabs) if !tabs.is_empty() => Strip::Tabs(tabs),
        _ => Strip::Unreadable,
    }
}

/// Tab names under the first tab strip of `window`.
fn strip_tabs(
    automation: &Obj,
    window: &Obj,
    window_number: usize,
    pid: u32,
) -> Option<Vec<OpenTab>> {
    let strip_kind = control_type_is(automation, UIA_TabControlTypeId)?;
    let strip = find(window, EL_FIND_FIRST, TreeScope_Descendants, &strip_kind)?;
    let item_kind = control_type_is(automation, UIA_TabItemControlTypeId)?;
    // Tabs may sit in groups inside the strip, so look below it, never above.
    let items = find(&strip, EL_FIND_ALL, TreeScope_Descendants, &item_kind)?;
    let mut tabs = Vec::new();
    for index in 0..array_len(&items) {
        let Some(item) = array_get(&items, index) else {
            continue;
        };
        let title = name_of(&item)
            .map(|raw| clean_tab_title(&raw))
            .unwrap_or_default();
        if title.is_empty() {
            continue;
        }
        tabs.push(OpenTab {
            pid,
            window: window_number,
            title,
            active: is_selected(&item),
        });
    }
    Some(tabs)
}

/// Read the tab strip of every target window.
pub(crate) fn read(targets: &[Target]) -> TabRead {
    let mut out = TabRead::default();
    let Some(_apartment) = Apartment::enter() else {
        out.unreadable = targets.len();
        return out;
    };
    let Some(automation) = create_automation() else {
        out.unreadable = targets.len();
        return out;
    };
    for (number, target) in targets.iter().enumerate() {
        match window_tabs(&automation, number, target) {
            Strip::Tabs(tabs) => out.tabs.extend(tabs),
            Strip::Private => out.private.push((target.pid, target.title.clone())),
            Strip::Unreadable => out.unreadable += 1,
        }
    }
    out
}
