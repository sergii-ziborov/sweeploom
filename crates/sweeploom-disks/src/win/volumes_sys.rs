//! Windows calls behind `volumes`: enumeration, volume information and space. Owner: D1.
//! Only this file talks to the volume APIs; the decoders stay in `volumes`.

use super::{DiskError, VolumeId, normalize_id, open_path, parse_disk_extents};
use crate::win::handle::{Handle, code, from_multi_wide, from_wide, ioctl, last_error, wide};
use windows_sys::Win32::Foundation::{ERROR_NO_MORE_FILES, INVALID_HANDLE_VALUE};
use windows_sys::Win32::Storage::FileSystem::{
    FindFirstVolumeW, FindNextVolumeW, FindVolumeClose, GetDiskFreeSpaceExW, GetDiskFreeSpaceW,
    GetVolumeInformationW, GetVolumeNameForVolumeMountPointW, GetVolumePathNameW,
    GetVolumePathNamesForVolumeNameW,
};

/// `\\?\Volume{guid}\` of every volume.
pub fn volume_names() -> Result<Vec<String>, DiskError> {
    let mut buf = [0_u16; 261];
    // SAFETY: `buf` is a writable buffer and its length in characters is passed.
    let find = unsafe { FindFirstVolumeW(buf.as_mut_ptr(), buf.len() as u32) };
    if find == INVALID_HANDLE_VALUE {
        return Err(crate::win::handle::map_error(last_error()));
    }
    let mut names = vec![from_wide(&buf)];
    loop {
        // SAFETY: `find` is a live search handle; `buf` is writable.
        let more = unsafe { FindNextVolumeW(find, buf.as_mut_ptr(), buf.len() as u32) };
        if more == 0 {
            break;
        }
        names.push(from_wide(&buf));
    }
    let done = last_error();
    // SAFETY: `find` came from `FindFirstVolumeW` and is closed once.
    unsafe { FindVolumeClose(find) };
    if done != ERROR_NO_MORE_FILES {
        return Err(crate::win::handle::map_error(done));
    }
    Ok(names)
}

/// `(disk number, offset, length)` per extent.
pub type Extents = Vec<(u32, u64, u64)>;

/// Disk extents of a volume, `Ok(None)` when it sits on no disk (optical, empty reader).
/// `Err` when the volume could not be asked at all, for example while another program
/// holds it locked: then the volume is somewhere on a disk and nobody knows where.
pub fn extents(id: &VolumeId) -> Result<Option<Extents>, DiskError> {
    let benign = |error: &DiskError| {
        matches!(error, DiskError::Unsupported(_) | DiskError::NotFound)
            || *error == crate::win::handle::map_error(21)
    };
    let handle = match Handle::open_query(&open_path(id)) {
        Ok(handle) => handle,
        Err(error) if benign(&error) => return Ok(None),
        Err(error) => return Err(error),
    };
    let bytes = match ioctl(&handle, code::VOLUME_GET_VOLUME_DISK_EXTENTS, &[], 64) {
        Ok(bytes) => bytes,
        Err(error) if benign(&error) => return Ok(None),
        Err(error) => return Err(error),
    };
    Ok(parse_disk_extents(&bytes).ok().filter(|v| !v.is_empty()))
}

/// Letters and mount points as paths.
pub fn paths_of(name: &str) -> Vec<String> {
    let wide_name = wide(name);
    let mut buf = vec![0_u16; 1024];
    let mut needed = 0_u32;
    // SAFETY: the name is NUL-terminated; `buf` and `needed` are live and sized as passed.
    let ok = unsafe {
        GetVolumePathNamesForVolumeNameW(
            wide_name.as_ptr(),
            buf.as_mut_ptr(),
            buf.len() as u32,
            &mut needed,
        )
    };
    if ok == 0 {
        return Vec::new();
    }
    from_multi_wide(&buf)
}

/// Label, file system name and the read-only flag; `None` when the volume cannot be read.
pub fn information(name: &str) -> Option<(String, String, bool)> {
    let wide_name = wide(name);
    let (mut label, mut fs) = ([0_u16; 261], [0_u16; 261]);
    let (mut serial, mut max_component, mut flags) = (0_u32, 0_u32, 0_u32);
    // SAFETY: every pointer refers to a live local of the documented type and the
    // two buffer lengths are in characters.
    let ok = unsafe {
        GetVolumeInformationW(
            wide_name.as_ptr(),
            label.as_mut_ptr(),
            label.len() as u32,
            &mut serial,
            &mut max_component,
            &mut flags,
            fs.as_mut_ptr(),
            fs.len() as u32,
        )
    };
    const FILE_READ_ONLY_VOLUME: u32 = 0x0008_0000;
    (ok != 0).then(|| {
        (
            from_wide(&label),
            from_wide(&fs),
            flags & FILE_READ_ONLY_VOLUME != 0,
        )
    })
}

/// Total and free bytes.
pub fn space(name: &str) -> (u64, u64) {
    let wide_name = wide(name);
    let (mut available, mut total, mut free) = (0_u64, 0_u64, 0_u64);
    // SAFETY: the name is NUL-terminated and the three out slots are live.
    let ok =
        unsafe { GetDiskFreeSpaceExW(wide_name.as_ptr(), &mut available, &mut total, &mut free) };
    if ok == 0 { (0, 0) } else { (total, free) }
}

/// Bytes per cluster, 0 when unknown.
pub fn cluster_bytes(name: &str) -> u32 {
    geometry(name).map_or(0, |(bytes, _)| bytes)
}

/// Bytes per cluster and total clusters.
pub fn geometry(name: &str) -> Option<(u32, u64)> {
    let wide_name = wide(name);
    let (mut per_cluster, mut per_sector, mut free, mut total) = (0_u32, 0_u32, 0_u32, 0_u32);
    // SAFETY: the name is NUL-terminated and the four out slots are live.
    let ok = unsafe {
        GetDiskFreeSpaceW(
            wide_name.as_ptr(),
            &mut per_cluster,
            &mut per_sector,
            &mut free,
            &mut total,
        )
    };
    (ok != 0).then(|| (per_cluster * per_sector, u64::from(total)))
}

/// The volume that holds `path`.
pub fn volume_of(path: &str) -> Option<VolumeId> {
    let wide_path = wide(path);
    let mut root = [0_u16; 261];
    // SAFETY: the path is NUL-terminated; `root` is writable with its length passed.
    let ok =
        unsafe { GetVolumePathNameW(wide_path.as_ptr(), root.as_mut_ptr(), root.len() as u32) };
    if ok == 0 {
        return None;
    }
    name_of_root(&from_wide(&root))
}

/// `\\?\Volume{guid}\` of a mount point such as `C:\`.
pub fn name_of_root(root: &str) -> Option<VolumeId> {
    let wide_root = wide(root);
    let mut name = [0_u16; 261];
    // SAFETY: the root is NUL-terminated; `name` is writable with its length passed.
    let ok = unsafe {
        GetVolumeNameForVolumeMountPointW(wide_root.as_ptr(), name.as_mut_ptr(), name.len() as u32)
    };
    (ok != 0).then(|| normalize_id(&from_wide(&name)))
}
