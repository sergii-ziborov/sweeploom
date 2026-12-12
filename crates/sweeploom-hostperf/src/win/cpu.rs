//! CPU: load split, clock and limits, scheduler counters, topology and caches.
//!
//! Load and its split come from per-processor times (`NtQuerySystemInformation`, the same numbers
//! `GetSystemTimes` sums); the clock from PDH `Processor Information` (`Processor Frequency` x
//! `% Processor Performance`); processes, threads and handles from `GetPerformanceInfo`; base and
//! limit clocks from `CallNtPowerInformation`. None of it needs admin rights.

use std::time::Instant;

use windows_sys::Win32::System::Power::{CallNtPowerInformation, ProcessorInformation};
use windows_sys::Win32::System::SystemInformation::GetTickCount64;

use super::calc::{self, Times};
use super::ffi;
use super::pdh::{Counter, Query};
use crate::{CoreExtra, CpuExtra, CpuStatic};

/// `PROCESSOR_POWER_INFORMATION`.
#[repr(C)]
#[derive(Clone, Copy, Default)]
struct PowerInfo {
    number: u32,
    max_mhz: u32,
    current_mhz: u32,
    limit_mhz: u32,
    max_idle: u32,
    current_idle: u32,
}

struct Counters {
    query: Query,
    perf: Counter,
    freq: Counter,
    limit: Counter,
    queue: Counter,
    switches: Counter,
    calls: Counter,
    core_freq: Counter,
    core_perf: Counter,
    parking: Counter,
}

/// State kept between readings: the previous times and the PDH query.
pub struct CpuReader {
    before: Option<(Instant, Times)>,
    pdh: Option<Counters>,
    highest: u32,
}

fn counters() -> Option<Counters> {
    let mut query = Query::new()?;
    let total = r"\Processor Information(_Total)\";
    Some(Counters {
        perf: query.add(&format!("{total}% Processor Performance")),
        freq: query.add(&format!("{total}Processor Frequency")),
        limit: query.add(&format!("{total}% Performance Limit")),
        queue: query.add(r"\System\Processor Queue Length"),
        switches: query.add(r"\System\Context Switches/sec"),
        calls: query.add(r"\System\System Calls/sec"),
        core_freq: query.add(r"\Processor Information(*)\Actual Frequency"),
        core_perf: query.add(r"\Processor Information(*)\% Processor Performance"),
        parking: query.add(r"\Processor Information(*)\Parking Status"),
        query,
    })
}

/// Logical processor index of a `Processor Information` instance: `"0,5"` is group 0 number 5.
fn processor_index(instance: &str) -> Option<usize> {
    let (group, number) = instance.split_once(',')?;
    Some(group.trim().parse::<usize>().ok()? * 64 + number.trim().parse::<usize>().ok()?)
}

fn power() -> Vec<PowerInfo> {
    let count = std::thread::available_parallelism().map_or(1, usize::from);
    let mut out = vec![PowerInfo::default(); count];
    let bytes = u32::try_from(count * std::mem::size_of::<PowerInfo>()).unwrap_or(0);
    // SAFETY: no input; the output buffer holds one record per logical processor.
    let status = unsafe {
        CallNtPowerInformation(
            ProcessorInformation,
            std::ptr::null(),
            0,
            out.as_mut_ptr().cast(),
            bytes,
        )
    };
    if status == 0 { out } else { Vec::new() }
}

impl CpuReader {
    /// Nothing read yet.
    #[must_use]
    pub fn new() -> Self {
        Self {
            before: None,
            pdh: None,
            highest: 0,
        }
    }

    /// One reading. `detail` adds per-processor clocks and parking.
    pub fn read(&mut self, detail: bool) -> CpuExtra {
        let now = Instant::now();
        let per_cpu = ffi::processor_times();
        let times = ffi::sum_times(&per_cpu);
        let mut cpu = CpuExtra::default();
        if let Some((at, before)) = self.before
            && let Some(split) = calc::split(before, times)
        {
            cpu.total_pct = Some(split.total);
            cpu.user_pct = Some(split.user);
            cpu.kernel_pct = Some(split.kernel);
            cpu.interrupt_pct = Some(split.interrupt);
            cpu.dpc_pct = Some(split.dpc);
            let secs = now.duration_since(at).as_secs_f64().max(0.001);
            cpu.interrupts_ps =
                Some(times.interrupts.saturating_sub(before.interrupts) as f64 / secs);
        }
        if !per_cpu.is_empty() {
            self.before = Some((now, times));
        }
        if let Some(info) = ffi::performance() {
            cpu.processes = Some(info.ProcessCount);
            cpu.threads = Some(info.ThreadCount);
            cpu.handles = Some(info.HandleCount);
        }
        // SAFETY: no arguments, no side effects.
        cpu.uptime_s = Some(unsafe { GetTickCount64() } / 1000);
        self.clock(&mut cpu, detail);
        if detail {
            cpu.power_plan = ffi::power_plan();
        }
        cpu
    }

    fn clock(&mut self, cpu: &mut CpuExtra, detail: bool) {
        let power = power();
        cpu.base_mhz = power.iter().map(|p| p.max_mhz).max().filter(|m| *m > 0);
        let limit = power.iter().map(|p| p.limit_mhz).max().filter(|m| *m > 0);
        if self.pdh.is_none() {
            self.pdh = counters();
        }
        let Some(pdh) = self.pdh.as_mut() else {
            return;
        };
        pdh.query.collect();
        let q = &pdh.query;
        let perf = q.value(pdh.perf);
        let freq = q.value(pdh.freq).filter(|f| *f > 0.0);
        if let (Some(perf), Some(freq)) = (perf, freq) {
            let clock = (freq * perf / 100.0).round() as u32;
            cpu.clock_mhz = Some(clock);
            cpu.perf_pct = Some(perf as f32);
            self.highest = self.highest.max(clock);
        }
        cpu.base_mhz = cpu.base_mhz.or(freq.map(|f| f as u32));
        cpu.max_mhz = (self.highest > 0).then_some(self.highest);
        let limit_pct = q.value(pdh.limit);
        cpu.limit_mhz = match (limit_pct, cpu.base_mhz) {
            (Some(pct), Some(base)) if pct < 99.5 => Some((f64::from(base) * pct / 100.0) as u32),
            _ => limit,
        };
        cpu.throttle = Some(calc::throttle(
            cpu.clock_mhz,
            cpu.base_mhz,
            limit_pct,
            cpu.total_pct.unwrap_or(0.0),
        ));
        cpu.queue_len = q.value(pdh.queue).map(|v| v as u32);
        cpu.ctx_switches_ps = q.value(pdh.switches);
        cpu.syscalls_ps = q.value(pdh.calls);
        if detail {
            cpu.cores = cores(q, pdh);
        }
    }
}

impl Default for CpuReader {
    fn default() -> Self {
        Self::new()
    }
}

fn cores(q: &Query, pdh: &Counters) -> Vec<CoreExtra> {
    let mut cores: Vec<CoreExtra> = Vec::new();
    let mut slot = |instance: &str| -> Option<usize> {
        let index = processor_index(instance)?;
        let at = match cores.iter().position(|c| c.index == index) {
            Some(at) => at,
            None => {
                cores.push(CoreExtra {
                    index,
                    ..CoreExtra::default()
                });
                cores.len() - 1
            }
        };
        Some(at)
    };
    let mut freq = Vec::new();
    for (name, value) in q.array(pdh.core_freq) {
        freq.extend(slot(&name).map(|at| (at, value)));
    }
    let mut perf = Vec::new();
    for (name, value) in q.array(pdh.core_perf) {
        perf.extend(slot(&name).map(|at| (at, value)));
    }
    let mut parked = Vec::new();
    for (name, value) in q.array(pdh.parking) {
        parked.extend(slot(&name).map(|at| (at, value)));
    }
    for (at, mhz) in freq {
        cores[at].clock_mhz = Some(mhz as u32).filter(|m| *m > 0);
    }
    for (at, pct) in perf {
        cores[at].perf_pct = Some(pct as f32);
    }
    for (at, status) in parked {
        cores[at].parked = Some(status >= 0.5);
    }
    cores.sort_by_key(|c| c.index);
    cores
}

/// Model, topology and caches (`GetLogicalProcessorInformationEx`, the registry).
#[must_use]
pub fn static_info() -> CpuStatic {
    let mut info = super::topology::parse(&ffi::processor_layout());
    let key = r"HARDWARE\DESCRIPTION\System\CentralProcessor\0";
    info.model = ffi::reg_text(key, "ProcessorNameString").unwrap_or_default();
    info.vendor = ffi::reg_text(key, "VendorIdentifier");
    info.arch = std::env::consts::ARCH.to_owned();
    if info.logical_cores == 0 {
        info.logical_cores = std::thread::available_parallelism()
            .map_or(1, |n| u32::try_from(usize::from(n)).unwrap_or(1));
    }
    info
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn processor_instances_give_their_index_and_totals_give_none() {
        assert_eq!(processor_index("0,5"), Some(5));
        assert_eq!(processor_index("1,2"), Some(66));
        assert_eq!(processor_index("_Total"), None);
        assert_eq!(processor_index("0,_Total"), None);
    }

    #[test]
    fn two_readings_give_a_split_and_the_static_facts_are_filled() {
        let mut reader = CpuReader::new();
        let first = reader.read(true);
        assert!(first.processes.is_some_and(|n| n > 0));
        std::thread::sleep(std::time::Duration::from_millis(120));
        let second = reader.read(true);
        let total = second.total_pct.expect("two readings give a load");
        assert!((0.0..=100.0).contains(&total));
        let info = static_info();
        assert!(info.logical_cores >= 1 && !info.arch.is_empty());
    }
}
