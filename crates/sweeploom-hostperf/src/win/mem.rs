//! Memory: composition, commit, pools, page files, faults, RAM hardware and per-process memory.
//!
//! `GlobalMemoryStatusEx` and `GetPerformanceInfo` give totals, commit, cache and pools; PDH gives
//! the standby priorities, the modified and free lists and the fault rates; the page file list
//! comes from `NtQuerySystemInformation(SystemPageFileInformation)`; the RAM modules from the SMBIOS
//! table. Task Manager's In use is total - modified - standby - free. No admin rights needed.

use std::collections::HashMap;
use std::time::Instant;

use windows_sys::Wdk::System::SystemInformation::NtQuerySystemInformation;
use windows_sys::Win32::Foundation::CloseHandle;
use windows_sys::Win32::System::ProcessStatus::{
    K32GetProcessMemoryInfo, PROCESS_MEMORY_COUNTERS, PROCESS_MEMORY_COUNTERS_EX,
};
use windows_sys::Win32::System::SystemInformation::{
    GetPhysicallyInstalledSystemMemory, GlobalMemoryStatusEx, MEMORYSTATUSEX,
};
use windows_sys::Win32::System::Threading::{OpenProcess, PROCESS_QUERY_LIMITED_INFORMATION};

use super::calc::dos_path;
use super::ffi;
use super::pdh::{Counter, Query};
use crate::pressure::{self, FAULTS_ELEVATED_PS};
use crate::{MemParts, PageFile, ProcMem};

/// `SystemPageFileInformation`.
const PAGE_FILE_INFO: i32 = 18;

struct Counters {
    query: Query,
    core: Counter,
    normal: Counter,
    reserve: Counter,
    modified: Counter,
    free: Counter,
    faults: Counter,
    hard: Counter,
    out: Counter,
}

/// State between readings.
pub struct MemReader {
    pdh: Option<Counters>,
    hard_since: Option<Instant>,
    private: HashMap<u32, (Instant, u64)>,
}

fn counters() -> Option<Counters> {
    let mut query = Query::new()?;
    let m = |name: &str| format!(r"\Memory\{name}");
    Some(Counters {
        core: query.add(&m("Standby Cache Core Bytes")),
        normal: query.add(&m("Standby Cache Normal Priority Bytes")),
        reserve: query.add(&m("Standby Cache Reserve Bytes")),
        modified: query.add(&m("Modified Page List Bytes")),
        free: query.add(&m("Free & Zero Page List Bytes")),
        faults: query.add(&m("Page Faults/sec")),
        hard: query.add(&m("Pages Input/sec")),
        out: query.add(&m("Pages Output/sec")),
        query,
    })
}

fn status() -> Option<MEMORYSTATUSEX> {
    // SAFETY: an all-zero struct is valid; dwLength tells the size.
    let mut status: MEMORYSTATUSEX = unsafe { std::mem::zeroed() };
    status.dwLength = u32::try_from(std::mem::size_of::<MEMORYSTATUSEX>()).unwrap_or(0);
    // SAFETY: `status` is writable and its length is set.
    (unsafe { GlobalMemoryStatusEx(&raw mut status) } != 0).then_some(status)
}

impl MemReader {
    /// Nothing read yet.
    #[must_use]
    pub fn new() -> Self {
        Self {
            pdh: None,
            hard_since: None,
            private: HashMap::new(),
        }
    }

    /// One reading. `detail` adds the page file list.
    pub fn read(&mut self, detail: bool) -> MemParts {
        let mut mem = MemParts::default();
        if let Some(status) = status() {
            mem.total = status.ullTotalPhys;
            mem.available = status.ullAvailPhys;
        }
        let mut page = 4096_u64;
        if let Some(info) = ffi::performance() {
            page = info.PageSize as u64;
            mem.commit_used = Some(info.CommitTotal as u64 * page);
            mem.commit_limit = Some(info.CommitLimit as u64 * page);
            mem.commit_peak = Some(info.CommitPeak as u64 * page);
            mem.cached = Some(info.SystemCache as u64 * page);
            mem.paged_pool = Some(info.KernelPaged as u64 * page);
            mem.nonpaged_pool = Some(info.KernelNonpaged as u64 * page);
        }
        let mut installed_kb = 0_u64;
        // SAFETY: `installed_kb` is a valid out pointer.
        if unsafe { GetPhysicallyInstalledSystemMemory(&raw mut installed_kb) } != 0 {
            mem.hardware_reserved = Some((installed_kb * 1024).saturating_sub(mem.total));
        }
        self.composition(&mut mem);
        mem.page_files = page_files(page);
        if !mem.page_files.is_empty() {
            mem.swap_used = Some(mem.page_files.iter().map(|f| f.used).sum());
            mem.swap_total = Some(mem.page_files.iter().map(|f| f.size).sum());
        }
        if !detail {
            mem.page_files.clear();
        }
        let hard_secs = self
            .hard_since
            .map_or(0, |at| at.elapsed().as_secs() as u32);
        let commit = mem.commit_used.zip(mem.commit_limit);
        (mem.pressure, mem.pressure_why) =
            pressure::windows(mem.total, mem.available, commit, hard_secs);
        mem
    }

    fn composition(&mut self, mem: &mut MemParts) {
        if self.pdh.is_none() {
            self.pdh = counters();
        }
        let Some(pdh) = self.pdh.as_mut() else {
            return;
        };
        pdh.query.collect();
        let q = &pdh.query;
        let bytes = |c: Counter| q.value(c).map(|v| v.max(0.0) as u64);
        mem.standby_core = bytes(pdh.core);
        mem.standby_normal = bytes(pdh.normal);
        mem.standby_reserve = bytes(pdh.reserve);
        mem.standby = match (mem.standby_core, mem.standby_normal, mem.standby_reserve) {
            (None, None, None) => None,
            (a, b, c) => Some(a.unwrap_or(0) + b.unwrap_or(0) + c.unwrap_or(0)),
        };
        mem.modified = bytes(pdh.modified);
        mem.free = bytes(pdh.free);
        if let (Some(modified), Some(standby), Some(free)) = (mem.modified, mem.standby, mem.free) {
            mem.in_use = Some(mem.total.saturating_sub(modified + standby + free));
        }
        mem.page_faults_ps = q.value(pdh.faults).map(|v| v as f32);
        mem.faults_ps = q.value(pdh.hard).map(|v| v as f32);
        mem.pages_out_ps = q.value(pdh.out).map(|v| v as f32);
        match mem.faults_ps {
            Some(rate) if rate > FAULTS_ELEVATED_PS => {
                self.hard_since.get_or_insert_with(Instant::now);
            }
            _ => self.hard_since = None,
        }
    }

    /// Memory of `pids` with the private-bytes growth over the last two seconds or so.
    pub fn process_memory(&mut self, pids: &[u32]) -> Vec<ProcMem> {
        let now = Instant::now();
        let mut out: Vec<ProcMem> = pids.iter().filter_map(|pid| one(*pid)).collect();
        let mut next = HashMap::with_capacity(out.len());
        for proc in &mut out {
            let Some(private) = proc.private_bytes else {
                continue;
            };
            let mut keep = (now, private);
            if let Some((at, old)) = self.private.get(&proc.pid).copied() {
                let secs = now.duration_since(at).as_secs_f64();
                if secs > 0.2 {
                    proc.growth_bps = Some((private as f64 - old as f64) / secs);
                }
                if secs < 2.0 {
                    keep = (at, old);
                }
            }
            next.insert(proc.pid, keep);
        }
        self.private = next;
        out
    }
}
impl Default for MemReader {
    fn default() -> Self {
        Self::new()
    }
}

fn one(pid: u32) -> Option<ProcMem> {
    // SAFETY: a query-only open; a null handle is checked.
    let handle = unsafe { OpenProcess(PROCESS_QUERY_LIMITED_INFORMATION, 0, pid) };
    if handle.is_null() {
        return None;
    }
    // SAFETY: an all-zero struct is valid; `cb` tells the size of the extended form.
    let mut counters: PROCESS_MEMORY_COUNTERS_EX = unsafe { std::mem::zeroed() };
    counters.cb = u32::try_from(std::mem::size_of::<PROCESS_MEMORY_COUNTERS_EX>()).unwrap_or(0);
    // SAFETY: the handle is open; the struct is `cb` bytes and starts like the basic form.
    let ok = unsafe {
        K32GetProcessMemoryInfo(
            handle,
            (&raw mut counters).cast::<PROCESS_MEMORY_COUNTERS>(),
            counters.cb,
        )
    };
    // SAFETY: the handle came from OpenProcess and is closed once.
    unsafe {
        CloseHandle(handle);
    }
    (ok != 0).then(|| ProcMem {
        pid,
        private_bytes: Some(counters.PrivateUsage as u64),
        working_set: counters.WorkingSetSize as u64,
        peak_working_set: Some(counters.PeakWorkingSetSize as u64),
        commit: Some(counters.PagefileUsage as u64),
        page_faults: Some(u64::from(counters.PageFaultCount)),
        growth_bps: None,
    })
}

/// Every page file: name, size, use and peak (pages times `page`).
fn page_files(page: u64) -> Vec<PageFile> {
    let mut buffer = vec![0_u64; 1024];
    let mut got = 0_u32;
    // SAFETY: the buffer is 8 KiB and `got` is a valid out pointer.
    let status = unsafe {
        NtQuerySystemInformation(
            PAGE_FILE_INFO,
            buffer.as_mut_ptr().cast(),
            8192,
            &raw mut got,
        )
    };
    if status < 0 || got == 0 {
        return Vec::new();
    }
    let base = buffer.as_ptr().cast::<u8>();
    let mut out = Vec::new();
    let mut at = 0_usize;
    while at + 32 <= got as usize {
        // SAFETY: `at + 32` is inside the bytes the call wrote; reads are unaligned-safe.
        let (next, size, used, peak, len, name) = unsafe {
            let p = base.add(at);
            (
                p.cast::<u32>().read_unaligned(),
                p.add(4).cast::<u32>().read_unaligned(),
                p.add(8).cast::<u32>().read_unaligned(),
                p.add(12).cast::<u32>().read_unaligned(),
                p.add(16).cast::<u16>().read_unaligned(),
                p.add(24).cast::<*const u16>().read_unaligned(),
            )
        };
        let buffer_end = base as usize + got as usize;
        let path = if name.is_null()
            || (name as usize) < base as usize
            || name as usize + usize::from(len) > buffer_end
        {
            String::new()
        } else {
            // SAFETY: the name lies inside the buffer the call filled, `len` bytes long.
            let units = unsafe { std::slice::from_raw_parts(name, usize::from(len) / 2) };
            dos_path(&String::from_utf16_lossy(units))
        };
        out.push(PageFile {
            path,
            size: u64::from(size) * page,
            used: u64::from(used) * page,
            peak: u64::from(peak) * page,
        });
        if next == 0 {
            break;
        }
        at += next as usize;
    }
    out
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn this_machine_gives_totals_commit_and_a_composition_that_adds_up() {
        let mut reader = MemReader::new();
        let mem = reader.read(true);
        assert!(mem.total > 0 && mem.available <= mem.total);
        assert!(mem.commit_used.is_some() && mem.commit_limit.is_some());
        if let (Some(in_use), Some(m), Some(s), Some(f)) =
            (mem.in_use, mem.modified, mem.standby, mem.free)
        {
            assert_eq!(in_use + m + s + f, mem.total.max(m + s + f));
        }
        assert!(mem.pressure != crate::Pressure::Unknown);
        let me = std::process::id();
        let procs = reader.process_memory(&[me]);
        assert_eq!(procs.len(), 1);
        assert!(procs[0].working_set > 0 && procs[0].private_bytes.is_some());
    }
}
