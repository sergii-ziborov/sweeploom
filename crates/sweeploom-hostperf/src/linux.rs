//! Linux readers (`/proc`, `/sys`). Plain file reads, no privileges, no subprocess. Builds on every
//! platform (it only reads files); elsewhere the files are missing and every field stays `None`.

#[path = "linux_parse.rs"]
pub mod parse;

use std::collections::HashMap;
use std::fs;
use std::time::Instant;

use crate::pressure;
use crate::win::calc::{self, Times};
use crate::{
    CpuExtra, CpuStatic, HostSource, HostStatic, IfDetail, IfTotals, MemParts, ProcMem, Reading,
    Want,
};

/// The Linux source. A unit value (the frozen `source()` builds it that way); the previous counters
/// for rates live with the thread that reads.
pub struct LinuxSource;

/// Counters of the previous reading.
#[derive(Default)]
struct State {
    before: Option<(Instant, Times, u64, u64)>,
    vm_before: Option<(Instant, HashMap<String, u64>)>,
    private: HashMap<u32, (Instant, u64)>,
}

thread_local! {
    static STATE: std::cell::RefCell<State> = std::cell::RefCell::new(State::default());
}

fn with<T>(f: impl FnOnce(&mut State) -> T) -> T {
    STATE.with(|state| f(&mut state.borrow_mut()))
}

fn read(path: &str) -> String {
    fs::read_to_string(path).unwrap_or_default()
}

fn sys_number(path: &str) -> Option<u64> {
    read(path).trim().parse().ok()
}

impl State {
    fn cpu(&mut self) -> CpuExtra {
        let now = Instant::now();
        let stat = parse::stat(&read("/proc/stat"));
        let mut cpu = CpuExtra::default();
        if let Some((at, times, ctxt, intr)) = self.before {
            let secs = now.duration_since(at).as_secs_f64().max(0.001);
            if let Some(s) = calc::split(times, stat.times) {
                cpu.total_pct = Some(s.total);
                cpu.user_pct = Some(s.user);
                cpu.kernel_pct = Some(s.kernel);
                cpu.interrupt_pct = Some(s.interrupt);
                cpu.dpc_pct = Some(s.dpc);
            }
            cpu.ctx_switches_ps = Some(stat.ctxt.saturating_sub(ctxt) as f64 / secs);
            cpu.interrupts_ps = Some(stat.intr.saturating_sub(intr) as f64 / secs);
        }
        self.before = Some((now, stat.times, stat.ctxt, stat.intr));
        cpu.queue_len = stat.running;
        if let Some((_, threads)) = parse::loadavg(&read("/proc/loadavg")) {
            cpu.threads = Some(threads);
        }
        cpu.processes = fs::read_dir("/proc").ok().map(|dir| {
            let n = dir
                .flatten()
                .filter(|e| {
                    e.file_name()
                        .to_string_lossy()
                        .bytes()
                        .all(|b| b.is_ascii_digit())
                })
                .count();
            u32::try_from(n).unwrap_or(u32::MAX)
        });
        cpu.uptime_s = read("/proc/uptime")
            .split_whitespace()
            .next()
            .and_then(|s| s.parse::<f64>().ok())
            .map(|s| s as u64);
        self.clock(&mut cpu, stat.cpus);
        cpu.temp_c = cpu_temp();
        cpu
    }

    fn clock(&self, cpu: &mut CpuExtra, cpus: usize) {
        let base = "/sys/devices/system/cpu/cpu";
        let khz: Vec<u64> = (0..cpus)
            .filter_map(|i| sys_number(&format!("{base}{i}/cpufreq/scaling_cur_freq")))
            .collect();
        if !khz.is_empty() {
            cpu.clock_mhz = Some((khz.iter().sum::<u64>() / khz.len() as u64 / 1000) as u32);
        }
        let mhz =
            |file: &str| sys_number(&format!("{base}0/cpufreq/{file}")).map(|k| (k / 1000) as u32);
        cpu.base_mhz = mhz("base_frequency");
        cpu.max_mhz = mhz("cpuinfo_max_freq");
        cpu.limit_mhz = mhz("scaling_max_freq");
        if let (Some(clock), Some(base)) = (cpu.clock_mhz, cpu.base_mhz.filter(|b| *b > 0)) {
            cpu.perf_pct = Some(clock as f32 * 100.0 / base as f32);
        }
        let limit = match (cpu.limit_mhz, cpu.max_mhz) {
            (Some(limit), Some(max)) if max > 0 => Some(f64::from(limit) * 100.0 / f64::from(max)),
            _ => None,
        };
        cpu.throttle = Some(calc::throttle(
            cpu.clock_mhz,
            cpu.base_mhz,
            limit,
            cpu.total_pct.unwrap_or(0.0),
        ));
    }

    fn mem(&mut self) -> MemParts {
        let mut mem = parse::mem_parts(&parse::meminfo(&read("/proc/meminfo")));
        mem.page_files = parse::swaps(&read("/proc/swaps"));
        let now = Instant::now();
        let vm = parse::vmstat(&read("/proc/vmstat"));
        if let Some((at, before)) = &self.vm_before {
            let secs = now.duration_since(*at).as_secs_f64().max(0.001);
            let rate = |key: &str| {
                Some((vm.get(key)?.saturating_sub(*before.get(key)?) as f64 / secs) as f32)
            };
            mem.faults_ps = rate("pgmajfault");
            mem.page_faults_ps = rate("pgfault");
            mem.pages_out_ps = rate("pswpout");
        }
        self.vm_before = Some((now, vm));
        let psi = parse::psi_some_avg10(&read("/proc/pressure/memory"));
        (mem.pressure, mem.pressure_why) = pressure::linux(mem.total, mem.available, psi);
        mem
    }
}

fn cpu_temp() -> Option<f32> {
    let dir = fs::read_dir("/sys/class/hwmon").ok()?;
    let mut best: Option<f32> = None;
    for entry in dir.flatten() {
        let path = entry.path();
        let name = fs::read_to_string(path.join("name")).unwrap_or_default();
        if !["coretemp", "k10temp", "zenpower", "cpu_thermal"].contains(&name.trim()) {
            continue;
        }
        for i in 1..32 {
            let file = path.join(format!("temp{i}_input"));
            if let Some(milli) = fs::read_to_string(file)
                .ok()
                .and_then(|t| t.trim().parse::<f32>().ok())
            {
                best = Some(best.map_or(milli / 1000.0, |b| b.max(milli / 1000.0)));
            }
        }
    }
    best
}

fn interfaces() -> Vec<IfTotals> {
    parse::net_dev(&read("/proc/net/dev"))
        .into_iter()
        .filter(|(name, ..)| name != "lo")
        .filter(|(name, ..)| fs::metadata(format!("/sys/class/net/{name}/device")).is_ok())
        .map(|(name, rx, tx)| {
            let wireless = fs::metadata(format!("/sys/class/net/{name}/wireless")).is_ok();
            let speed =
                sys_number(&format!("/sys/class/net/{name}/speed")).map(|mbps| mbps * 1_000_000);
            IfTotals {
                id: name.clone(),
                kind: parse::if_kind(&name, wireless),
                speed_bps: speed.filter(|s| *s > 0),
                name,
                rx,
                tx,
            }
        })
        .collect()
}

impl HostSource for LinuxSource {
    fn read(&mut self, want: Want) -> Reading {
        let _ = want;
        with(|state| Reading {
            at_ms: crate::now_ms(),
            cpu: state.cpu(),
            mem: state.mem(),
            net: interfaces(),
            gpu: None,
        })
    }

    fn gpu_present(&mut self) -> bool {
        false
    }

    fn static_info(&mut self) -> HostStatic {
        let (model, packages, physical, logical) = parse::cpuinfo(&read("/proc/cpuinfo"));
        let os = read("/etc/os-release")
            .lines()
            .find_map(|l| l.strip_prefix("PRETTY_NAME="))
            .map(|v| v.trim_matches('"').to_owned());
        HostStatic {
            cpu: CpuStatic {
                model: model.unwrap_or_default(),
                arch: std::env::consts::ARCH.to_owned(),
                packages,
                physical_cores: physical,
                logical_cores: logical,
                ..CpuStatic::default()
            },
            os,
            ..HostStatic::default()
        }
    }

    fn net_detail(&mut self) -> Vec<IfDetail> {
        let routes = parse::gateways(&read("/proc/net/route"));
        let dns = parse::nameservers(&read("/etc/resolv.conf"));
        interfaces()
            .into_iter()
            .map(|t| {
                let at = |file: &str| {
                    read(&format!("/sys/class/net/{}/{file}", t.id))
                        .trim()
                        .to_owned()
                };
                IfDetail {
                    description: t.name.clone(),
                    kind: Some(t.kind),
                    up: at("operstate") == "up",
                    mac: Some(at("address")).filter(|m| !m.is_empty()),
                    mtu: at("mtu").parse().ok(),
                    rx_speed_bps: t.speed_bps,
                    tx_speed_bps: t.speed_bps,
                    gateways: routes.get(&t.id).cloned().unwrap_or_default(),
                    dns: dns.clone(),
                    id: t.id,
                    name: t.name,
                    ..IfDetail::default()
                }
            })
            .collect()
    }

    fn process_memory(&mut self, pids: &[u32]) -> Vec<ProcMem> {
        with(|state| state.process_memory(pids))
    }
}

impl State {
    fn process_memory(&mut self, pids: &[u32]) -> Vec<ProcMem> {
        let now = Instant::now();
        let mut out = Vec::new();
        for &pid in pids {
            let status = parse::meminfo(&read(&format!("/proc/{pid}/status")));
            let Some(rss) = status.get("VmRSS").copied() else {
                continue;
            };
            let private = status
                .get("RssAnon")
                .copied()
                .map(|a| a + status.get("VmSwap").copied().unwrap_or(0));
            let growth = match (private, self.private.get(&pid)) {
                (Some(p), Some((at, before))) => Some(
                    (p as f64 - *before as f64) / now.duration_since(*at).as_secs_f64().max(0.001),
                ),
                _ => None,
            };
            if let Some(p) = private {
                self.private.insert(pid, (now, p));
            }
            out.push(ProcMem {
                pid,
                private_bytes: private,
                working_set: rss,
                peak_working_set: status.get("VmHWM").copied(),
                commit: status.get("VmData").copied(),
                page_faults: None,
                growth_bps: growth,
            });
        }
        out
    }
}
