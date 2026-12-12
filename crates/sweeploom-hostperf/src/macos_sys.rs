//! macOS system calls of the reader. Read-only; compiled on macOS only.

use std::cell::RefCell;
use std::ffi::CString;
use std::time::Instant;

use super::net::interfaces;
use super::{Pages, mem_parts};
use crate::win::calc::{self, Times};
use crate::{CpuExtra, CpuStatic, HostStatic, Reading};

/// `vm_statistics64` (152 bytes, `HOST_VM_INFO64`). Every field is declared for the layout.
#[allow(dead_code)]
#[repr(C)]
#[derive(Clone, Copy, Default)]
struct VmStats {
    free_count: u32,
    active_count: u32,
    inactive_count: u32,
    wire_count: u32,
    zero_fill_count: u64,
    reactivations: u64,
    pageins: u64,
    pageouts: u64,
    faults: u64,
    cow_faults: u64,
    lookups: u64,
    hits: u64,
    purges: u64,
    purgeable_count: u32,
    speculative_count: u32,
    decompressions: u64,
    compressions: u64,
    swapins: u64,
    swapouts: u64,
    compressor_page_count: u32,
    throttled_count: u32,
    external_page_count: u32,
    internal_page_count: u32,
    total_uncompressed_pages_in_compressor: u64,
}

/// `xsw_usage` of `vm.swapusage`.
#[allow(dead_code)]
#[repr(C)]
#[derive(Clone, Copy, Default)]
struct SwapUsage {
    total: u64,
    avail: u64,
    used: u64,
    pagesize: u32,
    encrypted: u32,
}

/// `timeval` of `kern.boottime`.
#[allow(dead_code)]
#[repr(C)]
#[derive(Clone, Copy, Default)]
struct BootTime {
    sec: i64,
    usec: i32,
}

const HOST_CPU_LOAD_INFO: i32 = 3;
const HOST_VM_INFO64: i32 = 4;

unsafe extern "C" {
    fn mach_host_self() -> u32;
    fn host_statistics(host: u32, flavor: i32, info: *mut i32, count: *mut u32) -> i32;
    fn host_statistics64(host: u32, flavor: i32, info: *mut i32, count: *mut u32) -> i32;
}

/// Previous counters for rates.
#[derive(Default)]
struct State {
    before: Option<(Instant, Times, u64)>,
}

thread_local! {
    static STATE: RefCell<State> = RefCell::new(State::default());
}

/// A `sysctl` value of plain-data type `T`.
fn sysctl<T: Copy + Default>(name: &str) -> Option<T> {
    let name = CString::new(name).ok()?;
    let mut value = T::default();
    let mut size = std::mem::size_of::<T>();
    // SAFETY: `value` is `size` bytes of plain data; no new value is set.
    let status = unsafe {
        libc::sysctlbyname(
            name.as_ptr(),
            (&raw mut value).cast(),
            &raw mut size,
            std::ptr::null_mut(),
            0,
        )
    };
    (status == 0).then_some(value)
}

/// A `sysctl` string.
fn sysctl_text(name: &str) -> Option<String> {
    let name = CString::new(name).ok()?;
    let mut buffer = vec![0_u8; 256];
    let mut size = buffer.len();
    // SAFETY: the buffer is `size` bytes; no new value is set.
    let status = unsafe {
        libc::sysctlbyname(
            name.as_ptr(),
            buffer.as_mut_ptr().cast(),
            &raw mut size,
            std::ptr::null_mut(),
            0,
        )
    };
    if status != 0 {
        return None;
    }
    let end = buffer
        .iter()
        .position(|b| *b == 0)
        .unwrap_or(size.min(buffer.len()));
    let text = String::from_utf8_lossy(&buffer[..end]).trim().to_owned();
    (!text.is_empty()).then_some(text)
}

/// CPU ticks and memory pages. `mach_host_self` is deprecated in `libc`, so both calls declare it
/// here; the host port is the caller's own and needs no privilege.
fn host() -> (Option<[u32; 4]>, Option<VmStats>) {
    // SAFETY: plain Mach calls with correctly sized out buffers and counts in 32-bit words.
    unsafe {
        let port = mach_host_self();
        let mut ticks = [0_u32; 4];
        let mut count = 4_u32;
        let cpu = (host_statistics(
            port,
            HOST_CPU_LOAD_INFO,
            ticks.as_mut_ptr().cast(),
            &raw mut count,
        ) == 0)
            .then_some(ticks);
        let mut vm = VmStats::default();
        let mut count = u32::try_from(std::mem::size_of::<VmStats>() / 4).unwrap_or(0);
        let mem = (host_statistics64(port, HOST_VM_INFO64, (&raw mut vm).cast(), &raw mut count)
            == 0)
            .then_some(vm);
        (cpu, mem)
    }
}

pub(super) fn read() -> Reading {
    let (ticks, vm) = host();
    let now = Instant::now();
    let page = sysctl::<u64>("hw.pagesize").unwrap_or(16_384);
    let total = sysctl::<u64>("hw.memsize").unwrap_or(0);
    let swap = sysctl::<SwapUsage>("vm.swapusage").map(|s| (s.used, s.total));
    let level =
        sysctl::<i32>("kern.memorystatus_vm_pressure_level").and_then(|l| u32::try_from(l).ok());
    let mut mem = vm.map_or_else(crate::MemParts::default, |v| {
        let pages = Pages {
            free: u64::from(v.free_count),
            wired: u64::from(v.wire_count),
            internal: u64::from(v.internal_page_count),
            external: u64::from(v.external_page_count),
            purgeable: u64::from(v.purgeable_count),
            speculative: u64::from(v.speculative_count),
            compressor: u64::from(v.compressor_page_count),
        };
        mem_parts(pages, page, total, swap, level)
    });
    let mut cpu = CpuExtra::default();
    let times = ticks.map(|t| Times {
        idle: u64::from(t[2]),
        kernel: u64::from(t[1]) + u64::from(t[2]),
        user: u64::from(t[0]) + u64::from(t[3]),
        ..Times::default()
    });
    let pageins = vm.map_or(0, |v| v.pageins);
    STATE.with(|state| {
        let mut state = state.borrow_mut();
        if let (Some((at, before, ins)), Some(times)) = (state.before, times) {
            if let Some(s) = calc::split(before, times) {
                cpu.total_pct = Some(s.total);
                cpu.user_pct = Some(s.user);
                cpu.kernel_pct = Some(s.kernel);
            }
            let secs = now.duration_since(at).as_secs_f64().max(0.001);
            mem.faults_ps = Some((pageins.saturating_sub(ins) as f64 / secs) as f32);
        }
        state.before = times.map(|t| (now, t, pageins));
    });
    cpu.uptime_s = sysctl::<BootTime>("kern.boottime").and_then(|boot| {
        let now = std::time::SystemTime::now()
            .duration_since(std::time::UNIX_EPOCH)
            .ok()?;
        now.as_secs().checked_sub(u64::try_from(boot.sec).ok()?)
    });
    Reading {
        at_ms: crate::now_ms(),
        cpu,
        mem,
        net: interfaces(),
        gpu: None,
    }
}

pub(super) fn static_info() -> HostStatic {
    let count = |name: &str| sysctl::<i32>(name).and_then(|n| u32::try_from(n).ok());
    let mut cpu = CpuStatic {
        model: sysctl_text("machdep.cpu.brand_string").unwrap_or_default(),
        arch: std::env::consts::ARCH.to_owned(),
        packages: count("hw.packages").unwrap_or(1),
        physical_cores: count("hw.physicalcpu").unwrap_or(0),
        logical_cores: count("hw.logicalcpu").unwrap_or(0),
        ..CpuStatic::default()
    };
    if count("hw.nperflevels").is_some_and(|n| n > 1) {
        cpu.performance_cores = count("hw.perflevel0.physicalcpu");
        cpu.efficiency_cores = count("hw.perflevel1.physicalcpu");
    }
    for (level, name) in [
        (1, "hw.l1dcachesize"),
        (2, "hw.l2cachesize"),
        (3, "hw.l3cachesize"),
    ] {
        if let Some(bytes) = sysctl::<u64>(name).filter(|b| *b > 0) {
            cpu.caches.push(crate::CacheInfo {
                level,
                kind: if level == 1 {
                    crate::CacheKind::Data
                } else {
                    crate::CacheKind::Unified
                },
                size_kib: u32::try_from(bytes / 1024).unwrap_or(u32::MAX),
                count: 1,
                ways: None,
                line_bytes: sysctl::<u64>("hw.cachelinesize").and_then(|b| u16::try_from(b).ok()),
            });
        }
    }
    HostStatic {
        cpu,
        os: sysctl_text("kern.osproductversion").map(|v| format!("macOS {v}")),
        ..HostStatic::default()
    }
}
