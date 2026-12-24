//! Read-only Windows Service Control Manager inventory.

use std::ptr;
use std::slice;
use std::time::SystemTime;

use windows_sys::Win32::System::Services::{
    CloseServiceHandle, ENUM_SERVICE_STATUS_PROCESSW, EnumServicesStatusExW, OpenSCManagerW,
    OpenServiceW, QUERY_SERVICE_CONFIGW, QueryServiceConfig2W, QueryServiceConfigW,
    SC_ENUM_PROCESS_INFO, SC_HANDLE, SC_MANAGER_ENUMERATE_SERVICE, SERVICE_AUTO_START,
    SERVICE_BOOT_START, SERVICE_CONFIG_DESCRIPTION, SERVICE_DEMAND_START, SERVICE_DESCRIPTIONW,
    SERVICE_DISABLED, SERVICE_PAUSED, SERVICE_QUERY_CONFIG, SERVICE_RUNNING, SERVICE_START_PENDING,
    SERVICE_STATE_ALL, SERVICE_STOP_PENDING, SERVICE_STOPPED, SERVICE_SYSTEM_START, SERVICE_WIN32,
};

use super::services::{ServiceRecord, ServiceReport, ServiceStatus, StartType, decode_multi_sz};

const MAX_ROUNDS: usize = 16;
const MAX_WIDE: usize = 32 * 1024;

struct Handle(SC_HANDLE);

impl Drop for Handle {
    fn drop(&mut self) {
        // SAFETY: this guard owns a handle returned by SCM and closes it once.
        unsafe { CloseServiceHandle(self.0) };
    }
}

/// Read a bounded NUL-terminated UTF-16 string owned by an SCM response buffer.
///
/// # Safety
/// `text` must be null or point to a readable NUL-terminated UTF-16 string.
unsafe fn wide(text: *const u16) -> String {
    if text.is_null() {
        return String::new();
    }
    let mut len = 0;
    // SAFETY: SCM guarantees a terminator; the cap also keeps corrupt metadata bounded.
    while len < MAX_WIDE && unsafe { *text.add(len) } != 0 {
        len += 1;
    }
    // SAFETY: exactly the initialized units inspected above are read.
    String::from_utf16_lossy(unsafe { slice::from_raw_parts(text, len) })
}

/// # Safety
/// `text` must be null or point to a readable double-NUL-terminated UTF-16 list.
unsafe fn dependencies(text: *const u16) -> Vec<String> {
    if text.is_null() {
        return Vec::new();
    }
    let mut units = Vec::new();
    let mut previous_zero = false;
    for index in 0..MAX_WIDE {
        // SAFETY: SCM supplies a double-NUL-terminated list; the cap bounds corruption.
        let unit = unsafe { *text.add(index) };
        units.push(unit);
        if unit == 0 && previous_zero {
            break;
        }
        previous_zero = unit == 0;
    }
    decode_multi_sz(&units)
}

fn status(raw: u32) -> ServiceStatus {
    match raw {
        SERVICE_RUNNING => ServiceStatus::Running,
        SERVICE_STOPPED => ServiceStatus::Stopped,
        SERVICE_PAUSED => ServiceStatus::Paused,
        SERVICE_START_PENDING => ServiceStatus::StartPending,
        SERVICE_STOP_PENDING => ServiceStatus::StopPending,
        other => ServiceStatus::Other(other),
    }
}

fn start_type(raw: u32) -> StartType {
    match raw {
        SERVICE_AUTO_START => StartType::Automatic,
        SERVICE_DEMAND_START => StartType::Manual,
        SERVICE_DISABLED => StartType::Disabled,
        SERVICE_BOOT_START => StartType::Boot,
        SERVICE_SYSTEM_START => StartType::System,
        other => StartType::Other(other),
    }
}

#[derive(Default)]
struct Metadata {
    start_type: u32,
    command: String,
    account: String,
    dependencies: Vec<String>,
    description: String,
}

fn metadata(manager: SC_HANDLE, name: &str) -> Option<Metadata> {
    let wide_name: Vec<u16> = name.encode_utf16().chain(Some(0)).collect();
    // SAFETY: manager is live and wide_name is NUL-terminated for this call.
    let service = unsafe { OpenServiceW(manager, wide_name.as_ptr(), SERVICE_QUERY_CONFIG) };
    if service.is_null() {
        return None;
    }
    let service = Handle(service);
    let mut needed = 0_u32;
    // SAFETY: the null/zero buffer requests the required size; `needed` is writable.
    unsafe {
        QueryServiceConfigW(service.0, ptr::null_mut(), 0, &mut needed);
    }
    if needed == 0 {
        return None;
    }
    let mut buffer = vec![0_u64; (needed as usize).div_ceil(8) + 8];
    // SAFETY: the aligned buffer is writable for the supplied byte count.
    let ok = unsafe {
        QueryServiceConfigW(
            service.0,
            buffer.as_mut_ptr().cast(),
            (buffer.len() * 8) as u32,
            &mut needed,
        )
    };
    if ok == 0 {
        return None;
    }
    // SAFETY: a successful call initialized this structure and its string pointers.
    let config = unsafe { &*buffer.as_ptr().cast::<QUERY_SERVICE_CONFIGW>() };
    // SAFETY: all pointers belong to the live configuration buffer.
    let mut out = Metadata {
        start_type: config.dwStartType,
        command: unsafe { wide(config.lpBinaryPathName) },
        account: unsafe { wide(config.lpServiceStartName) },
        dependencies: unsafe { dependencies(config.lpDependencies) },
        description: String::new(),
    };

    let mut description_bytes = 0_u32;
    // SAFETY: optional description size query with a null buffer.
    unsafe {
        QueryServiceConfig2W(
            service.0,
            SERVICE_CONFIG_DESCRIPTION,
            ptr::null_mut(),
            0,
            &mut description_bytes,
        );
    }
    if description_bytes > 0 {
        let mut description = vec![0_u64; (description_bytes as usize).div_ceil(8) + 8];
        // SAFETY: the aligned buffer is writable for the supplied byte count.
        let ok = unsafe {
            QueryServiceConfig2W(
                service.0,
                SERVICE_CONFIG_DESCRIPTION,
                description.as_mut_ptr().cast(),
                (description.len() * 8) as u32,
                &mut description_bytes,
            )
        };
        if ok != 0 {
            // SAFETY: success initialized SERVICE_DESCRIPTIONW and its string pointer.
            let value = unsafe { &*description.as_ptr().cast::<SERVICE_DESCRIPTIONW>() };
            // SAFETY: the description string belongs to the live response buffer.
            out.description = unsafe { wide(value.lpDescription) };
        }
    }
    Some(out)
}

pub(super) fn load() -> ServiceReport {
    let mut report = ServiceReport {
        services: Vec::new(),
        issues: Vec::new(),
        captured_at: SystemTime::now(),
    };
    // SAFETY: null machine/database names select the local active SCM database.
    let manager = unsafe { OpenSCManagerW(ptr::null(), ptr::null(), SC_MANAGER_ENUMERATE_SERVICE) };
    if manager.is_null() {
        report
            .issues
            .push("The Service Control Manager could not be read.".to_owned());
        return report;
    }
    let manager = Handle(manager);
    let mut buffer = vec![0_u64; 8192];
    let mut resume = 0_u32;
    for _ in 0..MAX_ROUNDS {
        let (mut needed, mut count) = (0_u32, 0_u32);
        // SAFETY: all output pointers are live and the aligned buffer is writable.
        let ok = unsafe {
            EnumServicesStatusExW(
                manager.0,
                SC_ENUM_PROCESS_INFO,
                SERVICE_WIN32,
                SERVICE_STATE_ALL,
                buffer.as_mut_ptr().cast(),
                (buffer.len() * 8) as u32,
                &mut needed,
                &mut count,
                &mut resume,
                ptr::null(),
            )
        };
        if ok == 0 && count == 0 && needed == 0 {
            report
                .issues
                .push("The service listing ended unexpectedly.".to_owned());
            break;
        }
        let items = buffer.as_ptr().cast::<ENUM_SERVICE_STATUS_PROCESSW>();
        for index in 0..count as usize {
            // SAFETY: the call wrote `count` entries and name pointers into this buffer.
            let item = unsafe { &*items.add(index) };
            // SAFETY: both strings belong to the live enumeration buffer.
            let (name, display_name) =
                unsafe { (wide(item.lpServiceName), wide(item.lpDisplayName)) };
            if name.is_empty() {
                continue;
            }
            let details = metadata(manager.0, &name);
            if details.is_none() {
                report
                    .issues
                    .push(format!("{name}: configuration unavailable"));
            }
            let details = details.unwrap_or_default();
            report.services.push(ServiceRecord {
                name,
                display_name,
                status: status(item.ServiceStatusProcess.dwCurrentState),
                start_type: start_type(details.start_type),
                pid: item.ServiceStatusProcess.dwProcessId,
                command: details.command,
                account: details.account,
                dependencies: details.dependencies,
                description: details.description,
            });
        }
        if ok != 0 {
            break;
        }
        if needed == 0 {
            break;
        }
        let want = (needed as usize).div_ceil(8) + 64;
        if want > buffer.len() {
            buffer.resize(want, 0);
        }
    }
    report.services.sort_by_cached_key(|service| {
        (
            service.display_name.to_lowercase(),
            service.name.to_lowercase(),
        )
    });
    report.issues.sort();
    report.issues.dedup();
    report
}
