//! A scratch VHDX for the elevated operation test: created in a fresh temp folder, attached
//! for the life of the guard, detached and deleted on drop (also on panic). Windows only.

#![cfg(windows)]
#![allow(dead_code, unsafe_code)]

use std::path::PathBuf;

use sweeploom_disks::{Bus, DiskSnapshot};
use windows_sys::Win32::Foundation::{CloseHandle, HANDLE};
use windows_sys::Win32::Storage::Vhd::{
    ATTACH_VIRTUAL_DISK_FLAG_NONE, ATTACH_VIRTUAL_DISK_PARAMETERS, ATTACH_VIRTUAL_DISK_VERSION_1,
    AttachVirtualDisk, CREATE_VIRTUAL_DISK_FLAG_NONE, CREATE_VIRTUAL_DISK_PARAMETERS,
    CREATE_VIRTUAL_DISK_VERSION_2, CreateVirtualDisk, DETACH_VIRTUAL_DISK_FLAG_NONE,
    DetachVirtualDisk, GetVirtualDiskPhysicalPath, VIRTUAL_DISK_ACCESS_NONE, VIRTUAL_STORAGE_TYPE,
    VIRTUAL_STORAGE_TYPE_DEVICE_VHDX, VIRTUAL_STORAGE_TYPE_VENDOR_MICROSOFT,
};

/// The size of the scratch disk: 2 GiB.
pub const SIZE: u64 = 2 << 30;

/// The test runs only when asked for, on an elevated prompt.
#[must_use]
pub fn wanted() -> bool {
    std::env::var("SWEEPLOOM_DISK_VHDX_TEST").as_deref() == Ok("1")
        && sweeploom_disks::win::host::is_elevated()
}

fn wide(text: &str) -> Vec<u16> {
    text.encode_utf16().chain(std::iter::once(0)).collect()
}

/// An attached scratch VHDX.
pub struct Scratch {
    handle: HANDLE,
    folder: PathBuf,
    /// Its disk number.
    pub number: u32,
}

impl Scratch {
    /// Create and attach a dynamic VHDX of [`SIZE`] bytes in `%TEMP%\sweeploom-vhdx-{random}`.
    pub fn new() -> Self {
        let folder = std::env::temp_dir().join(format!(
            "sweeploom-vhdx-{}",
            &sweeploom_disks::protocol::new_id()[..12]
        ));
        std::fs::create_dir_all(&folder).expect("temp folder");
        let file = wide(&folder.join("t.vhdx").to_string_lossy());
        let kind = VIRTUAL_STORAGE_TYPE {
            DeviceId: VIRTUAL_STORAGE_TYPE_DEVICE_VHDX,
            VendorId: VIRTUAL_STORAGE_TYPE_VENDOR_MICROSOFT,
        };
        let mut create = CREATE_VIRTUAL_DISK_PARAMETERS {
            Version: CREATE_VIRTUAL_DISK_VERSION_2,
            ..Default::default()
        };
        create.Anonymous.Version2.MaximumSize = SIZE;
        let mut handle: HANDLE = std::ptr::null_mut();
        // SAFETY: every pointer is valid for the call; the handle is closed on drop.
        let code = unsafe {
            CreateVirtualDisk(
                &kind,
                file.as_ptr(),
                VIRTUAL_DISK_ACCESS_NONE,
                std::ptr::null_mut(),
                CREATE_VIRTUAL_DISK_FLAG_NONE,
                0,
                &create,
                std::ptr::null(),
                &mut handle,
            )
        };
        assert_eq!(code, 0, "CreateVirtualDisk");
        let mut scratch = Self {
            handle,
            folder,
            number: u32::MAX,
        };
        let attach = ATTACH_VIRTUAL_DISK_PARAMETERS {
            Version: ATTACH_VIRTUAL_DISK_VERSION_1,
            ..Default::default()
        };
        // SAFETY: the handle is valid; the attachment ends when the handle closes.
        let code = unsafe {
            AttachVirtualDisk(
                handle,
                std::ptr::null_mut(),
                ATTACH_VIRTUAL_DISK_FLAG_NONE,
                0,
                &attach,
                std::ptr::null(),
            )
        };
        assert_eq!(code, 0, "AttachVirtualDisk");
        scratch.number = scratch.physical_number().expect("disk number");
        scratch
    }

    /// The disk number Windows gave the attached VHDX, asked again each time.
    fn physical_number(&self) -> Option<u32> {
        let mut buffer = vec![0u16; 512];
        let mut bytes = (buffer.len() * 2) as u32;
        // SAFETY: the buffer holds `bytes` bytes.
        let code =
            unsafe { GetVirtualDiskPhysicalPath(self.handle, &mut bytes, buffer.as_mut_ptr()) };
        if code != 0 {
            return None;
        }
        let text = String::from_utf16_lossy(&buffer);
        let text = text.trim_end_matches('\0').to_ascii_uppercase();
        text.strip_prefix("\\\\.\\PHYSICALDRIVE")?.parse().ok()
    }

    /// The guard before every step: the disk is still our VHDX (the handle to the file maps to
    /// this number), file-backed virtual, and exactly [`SIZE`]. Panics before any operation
    /// otherwise.
    pub fn guard(&self, snap: &DiskSnapshot) {
        assert_eq!(
            self.physical_number(),
            Some(self.number),
            "the scratch VHDX moved"
        );
        let disk = snap
            .disks
            .iter()
            .find(|d| d.id.number == self.number)
            .expect("the scratch disk is in the snapshot");
        assert_eq!(disk.bus, Bus::Virtual, "not a virtual disk");
        assert_eq!(disk.size, SIZE, "not the scratch size");
        assert!(!disk.system_disk, "the scratch disk is a system disk");
    }
}

impl Drop for Scratch {
    fn drop(&mut self) {
        // SAFETY: the handle came from CreateVirtualDisk and is closed once.
        unsafe {
            DetachVirtualDisk(self.handle, DETACH_VIRTUAL_DISK_FLAG_NONE, 0);
            CloseHandle(self.handle);
        }
        let _ = std::fs::remove_dir_all(&self.folder);
    }
}
