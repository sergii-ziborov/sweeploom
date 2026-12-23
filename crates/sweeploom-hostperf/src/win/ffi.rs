//! Small read-only Windows calls shared by the readers. Nothing here needs admin rights, writes
//! anything or starts a process.

use windows_sys::Wdk::System::SystemInformation::{
    NtQuerySystemInformation, SystemProcessorPerformanceInformation,
};
use windows_sys::Win32::Foundation::LocalFree;
use windows_sys::Win32::System::Power::{PowerGetActiveScheme, PowerReadFriendlyName};
use windows_sys::Win32::System::ProcessStatus::{GetPerformanceInfo, PERFORMANCE_INFORMATION};
use windows_sys::Win32::System::Registry::{
    HKEY_LOCAL_MACHINE, RRF_RT_REG_DWORD, RRF_RT_REG_QWORD, RRF_RT_REG_SZ, RegGetValueW,
};
use windows_sys::Win32::System::SystemInformation::{
    GetLogicalProcessorInformationEx, GetSystemFirmwareTable, RSMB, RelationAll,
};

use super::calc::Times;
use super::pdh::wide_buf;

/// `text` as NUL-terminated UTF-16.
pub fn wide(text: &str) -> Vec<u16> {
    text.encode_utf16().chain(std::iter::once(0)).collect()
}

/// A `REG_SZ` value under `HKEY_LOCAL_MACHINE`.
pub fn reg_text(key: &str, value: &str) -> Option<String> {
    let (key, value) = (wide(key), wide(value));
    let mut buffer = vec![0_u16; 512];
    let mut size = u32::try_from(buffer.len() * 2).unwrap_or(0);
    // SAFETY: the strings are NUL-terminated, the buffer is `size` bytes and `size` is a valid
    // in/out pointer.
    let status = unsafe {
        RegGetValueW(
            HKEY_LOCAL_MACHINE,
            key.as_ptr(),
            value.as_ptr(),
            RRF_RT_REG_SZ,
            std::ptr::null_mut(),
            buffer.as_mut_ptr().cast(),
            &raw mut size,
        )
    };
    let text = wide_buf(&buffer).trim().to_owned();
    (status == 0 && !text.is_empty()).then_some(text)
}

/// A `REG_DWORD` or `REG_QWORD` value under `HKEY_LOCAL_MACHINE`.
pub fn reg_number(key: &str, value: &str) -> Option<u64> {
    let (key, value) = (wide(key), wide(value));
    let mut number = 0_u64;
    let mut size = 8_u32;
    // SAFETY: as above; the out buffer is 8 bytes, enough for both types.
    let status = unsafe {
        RegGetValueW(
            HKEY_LOCAL_MACHINE,
            key.as_ptr(),
            value.as_ptr(),
            RRF_RT_REG_DWORD | RRF_RT_REG_QWORD,
            std::ptr::null_mut(),
            (&raw mut number).cast(),
            &raw mut size,
        )
    };
    (status == 0).then_some(number)
}

/// Names of the subkeys of a key under `HKEY_LOCAL_MACHINE`.
pub fn reg_subkeys(key: &str) -> Vec<String> {
    use windows_sys::Win32::System::Registry::{
        HKEY, KEY_READ, RegCloseKey, RegEnumKeyExW, RegOpenKeyExW,
    };
    let key = wide(key);
    let mut handle: HKEY = std::ptr::null_mut();
    // SAFETY: a read-only open of an existing key; `handle` is a valid out pointer.
    if unsafe {
        RegOpenKeyExW(
            HKEY_LOCAL_MACHINE,
            key.as_ptr(),
            0,
            KEY_READ,
            &raw mut handle,
        )
    } != 0
    {
        return Vec::new();
    }
    let mut out = Vec::new();
    for index in 0..64 {
        let mut name = [0_u16; 256];
        let mut len = 256_u32;
        // SAFETY: the handle is open and `name` holds `len` characters.
        let status = unsafe {
            RegEnumKeyExW(
                handle,
                index,
                name.as_mut_ptr(),
                &raw mut len,
                std::ptr::null(),
                std::ptr::null_mut(),
                std::ptr::null_mut(),
                std::ptr::null_mut(),
            )
        };
        if status != 0 {
            break;
        }
        out.push(wide_buf(&name));
    }
    // SAFETY: the key was opened above and is closed once.
    unsafe { RegCloseKey(handle) };
    out
}

/// The friendly name of the active power plan, such as "Balanced".
pub fn power_plan() -> Option<String> {
    let mut scheme = std::ptr::null_mut();
    // SAFETY: a null root key means the default; `scheme` receives a LocalAlloc'd GUID.
    if unsafe { PowerGetActiveScheme(std::ptr::null_mut(), &raw mut scheme) } != 0
        || scheme.is_null()
    {
        return None;
    }
    let mut buffer = vec![0_u8; 512];
    let mut size = u32::try_from(buffer.len()).unwrap_or(0);
    // SAFETY: `scheme` is valid until freed below; the buffer is `size` bytes.
    let status = unsafe {
        PowerReadFriendlyName(
            std::ptr::null_mut(),
            scheme,
            std::ptr::null(),
            std::ptr::null(),
            buffer.as_mut_ptr(),
            &raw mut size,
        )
    };
    // SAFETY: the GUID was allocated by PowerGetActiveScheme with LocalAlloc.
    unsafe {
        LocalFree(scheme.cast());
    }
    let units: Vec<u16> = buffer
        .as_chunks::<2>()
        .0
        .iter()
        .map(|pair| u16::from_le_bytes([pair[0], pair[1]]))
        .collect();
    let name = wide_buf(&units);
    (status == 0 && !name.is_empty()).then_some(name)
}

/// `GetPerformanceInfo`: commit, cache, kernel pools, handles, processes and threads.
pub fn performance() -> Option<PERFORMANCE_INFORMATION> {
    // SAFETY: an all-zero struct is valid; `cb` tells the size.
    let mut info: PERFORMANCE_INFORMATION = unsafe { std::mem::zeroed() };
    info.cb = u32::try_from(std::mem::size_of::<PERFORMANCE_INFORMATION>()).unwrap_or(0);
    // SAFETY: `info` is writable and `cb` bytes long.
    (unsafe { GetPerformanceInfo(&raw mut info, info.cb) } != 0).then_some(info)
}

/// The raw SMBIOS table without its 8-byte header.
pub fn smbios() -> Vec<u8> {
    // SAFETY: a null buffer of size 0 asks for the size.
    let size = unsafe { GetSystemFirmwareTable(RSMB, 0, std::ptr::null_mut(), 0) };
    if size <= 8 {
        return Vec::new();
    }
    let mut buffer = vec![0_u8; size as usize];
    // SAFETY: the buffer is `size` bytes.
    let got = unsafe { GetSystemFirmwareTable(RSMB, 0, buffer.as_mut_ptr(), size) };
    if got as usize > buffer.len() || got <= 8 {
        return Vec::new();
    }
    let len = u32::from_le_bytes([buffer[4], buffer[5], buffer[6], buffer[7]]) as usize;
    buffer
        .get(8..8 + len.min(got as usize - 8))
        .map(<[u8]>::to_vec)
        .unwrap_or_default()
}

/// The `GetLogicalProcessorInformationEx(RelationAll)` buffer.
pub fn processor_layout() -> Vec<u8> {
    let mut size = 0_u32;
    // SAFETY: a null buffer asks for the size.
    unsafe { GetLogicalProcessorInformationEx(RelationAll, std::ptr::null_mut(), &raw mut size) };
    if size == 0 {
        return Vec::new();
    }
    // u64 storage keeps the records aligned.
    let mut buffer = vec![0_u64; (size as usize).div_ceil(8)];
    // SAFETY: the buffer holds at least `size` bytes.
    let ok = unsafe {
        GetLogicalProcessorInformationEx(RelationAll, buffer.as_mut_ptr().cast(), &raw mut size)
    };
    if ok == 0 {
        return Vec::new();
    }
    let bytes: Vec<u8> = buffer.iter().flat_map(|w| w.to_le_bytes()).collect();
    bytes[..(size as usize).min(bytes.len())].to_vec()
}

/// `SYSTEM_PROCESSOR_PERFORMANCE_INFORMATION`.
#[repr(C)]
#[derive(Clone, Copy, Default)]
struct ProcessorTimes {
    idle: i64,
    kernel: i64,
    user: i64,
    dpc: i64,
    interrupt: i64,
    interrupts: u32,
}

/// Times of every logical processor (first processor group).
pub fn processor_times() -> Vec<Times> {
    let count = std::thread::available_parallelism()
        .map_or(64, usize::from)
        .max(1)
        * 2;
    let mut buffer = vec![ProcessorTimes::default(); count];
    let mut got = 0_u32;
    let bytes = u32::try_from(count * std::mem::size_of::<ProcessorTimes>()).unwrap_or(0);
    // SAFETY: the buffer is `bytes` long and `got` is a valid out pointer.
    let status = unsafe {
        NtQuerySystemInformation(
            SystemProcessorPerformanceInformation,
            buffer.as_mut_ptr().cast(),
            bytes,
            &raw mut got,
        )
    };
    if status < 0 {
        return Vec::new();
    }
    let n = got as usize / std::mem::size_of::<ProcessorTimes>();
    let t = |v: i64| u64::try_from(v).unwrap_or(0);
    buffer
        .iter()
        .take(n)
        .map(|p| Times {
            idle: t(p.idle),
            kernel: t(p.kernel),
            user: t(p.user),
            dpc: t(p.dpc),
            interrupt: t(p.interrupt),
            interrupts: u64::from(p.interrupts),
        })
        .collect()
}

/// Sum per-processor times.
#[must_use]
pub fn sum_times(all: &[Times]) -> Times {
    all.iter().fold(Times::default(), |a, b| Times {
        idle: a.idle + b.idle,
        kernel: a.kernel + b.kernel,
        user: a.user + b.user,
        dpc: a.dpc + b.dpc,
        interrupt: a.interrupt + b.interrupt,
        interrupts: a.interrupts + b.interrupts,
    })
}
