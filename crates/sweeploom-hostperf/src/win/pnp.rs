//! Present display adapters and compute accelerators from Plug and Play (CfgMgr32): instance id,
//! PCI ids, name, driver and Device Manager problem code. Names and drivers come from the
//! registry (`Enum\<id>` names the driver key under `Control\Class`). Read-only, no admin rights.

use windows_sys::Win32::Devices::DeviceAndDriverInstallation::{
    CM_GETIDLIST_FILTER_CLASS, CM_GETIDLIST_FILTER_PRESENT, CM_Get_DevNode_Status,
    CM_Get_Device_ID_List_SizeW, CM_Get_Device_ID_ListW, CM_LOCATE_DEVNODE_NORMAL,
    CM_Locate_DevNodeW, CR_BUFFER_SMALL, CR_SUCCESS, DN_HAS_PROBLEM,
};

use super::ffi::{self, wide};
use super::gpu_match::{PnpDevice, desc_text, multi_sz, pci_ids};
use crate::DriverInfo;
use crate::gpu_kind::parse_driver_date;

/// Device setup class "Display".
const DISPLAY: &str = "{4d36e968-e325-11ce-bfc1-08002be10318}";
/// Device setup class "ComputeAccelerator" (NPUs).
const ACCELERATOR: &str = "{f01a9d53-3ff6-48d2-9f97-c8a7004be10c}";

/// Instance ids of the present devices of one setup class.
fn ids(class: &str) -> Vec<String> {
    let filter = wide(class);
    let flags = CM_GETIDLIST_FILTER_CLASS | CM_GETIDLIST_FILTER_PRESENT;
    // A device may arrive between the size and the list; then the size is asked again.
    for _ in 0..4 {
        let mut len = 0_u32;
        // SAFETY: `filter` is NUL-terminated and `len` is a valid out pointer.
        let status = unsafe { CM_Get_Device_ID_List_SizeW(&raw mut len, filter.as_ptr(), flags) };
        if status != CR_SUCCESS || len == 0 || len > 1 << 20 {
            return Vec::new();
        }
        let mut buf = vec![0_u16; len as usize];
        // SAFETY: `buf` holds `len` UTF-16 units, the length passed.
        let status =
            unsafe { CM_Get_Device_ID_ListW(filter.as_ptr(), buf.as_mut_ptr(), len, flags) };
        match status {
            CR_SUCCESS => return multi_sz(&buf),
            CR_BUFFER_SMALL => {}
            _ => return Vec::new(),
        }
    }
    Vec::new()
}

/// Name and driver from the registry.
fn device(id: String, accelerator: bool) -> PnpDevice {
    let enum_key = format!(r"SYSTEM\CurrentControlSet\Enum\{id}");
    let class_key = ffi::reg_text(&enum_key, "Driver")
        .map(|driver| format!(r"SYSTEM\CurrentControlSet\Control\Class\{driver}"));
    let class = |value: &str| {
        class_key
            .as_deref()
            .and_then(|key| ffi::reg_text(key, value))
    };
    let name = class("DriverDesc")
        .or_else(|| ffi::reg_text(&enum_key, "FriendlyName"))
        .or_else(|| ffi::reg_text(&enum_key, "DeviceDesc").map(|d| desc_text(&d)))
        .filter(|n| !n.is_empty());
    let driver = DriverInfo {
        version: class("DriverVersion"),
        date: class("DriverDate").as_deref().and_then(parse_driver_date),
        provider: class("ProviderName"),
    };
    let (ven, dev, subsys) = pci_ids(&id);
    PnpDevice {
        id,
        accelerator,
        ven,
        dev,
        subsys,
        name,
        driver,
        problem: None,
    }
}

/// Every present display adapter and compute accelerator, with problem codes.
pub fn devices() -> Vec<PnpDevice> {
    let mut out: Vec<PnpDevice> = ids(DISPLAY)
        .into_iter()
        .map(|id| device(id, false))
        .chain(ids(ACCELERATOR).into_iter().map(|id| device(id, true)))
        .collect();
    refresh_problems(&mut out);
    out
}

/// The Device Manager problem code of one device; `None` when it has none or is gone.
fn problem(id: &str) -> Option<u32> {
    let id = wide(id);
    let mut node = 0_u32;
    // SAFETY: `id` is NUL-terminated and `node` is a valid out pointer.
    let status =
        unsafe { CM_Locate_DevNodeW(&raw mut node, id.as_ptr(), CM_LOCATE_DEVNODE_NORMAL) };
    if status != CR_SUCCESS {
        return None;
    }
    let (mut flags, mut code) = (0_u32, 0_u32);
    // SAFETY: `node` was just located; both out pointers are valid.
    let status = unsafe { CM_Get_DevNode_Status(&raw mut flags, &raw mut code, node, 0) };
    (status == CR_SUCCESS && flags & DN_HAS_PROBLEM != 0).then_some(code)
}

/// Read the problem codes again; `true` when one changed.
pub fn refresh_problems(devs: &mut [PnpDevice]) -> bool {
    let mut changed = false;
    for d in devs {
        let now = problem(&d.id);
        changed |= now != d.problem;
        d.problem = now;
    }
    changed
}
