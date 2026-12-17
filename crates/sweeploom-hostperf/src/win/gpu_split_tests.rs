use std::collections::HashMap;

use super::super::calc::EngineSample;
use super::super::gpu_build::{AdapterMem, Known, build};
use super::*;
use crate::{AdapterKind, GpuIssue, GpuNow};

const IGPU: &str = "0x00000000_0x0000C3F2";
const NPU: &str = "0x00000000_0x000113E6";
const BASIC: &str = "0x00000000_0x00000001";
const MIB: u64 = 1 << 20;
const NOW: u64 = 1_796_904_000;

fn sample(pid: u32, luid: &str, kind: &str, pct: f32) -> EngineSample {
    EngineSample {
        pid,
        luid: luid.to_owned(),
        kind: kind.to_owned(),
        pct,
    }
}

fn owner_samples() -> Vec<EngineSample> {
    vec![
        sample(100, IGPU, "3D", 7.0),
        sample(200, IGPU, "Copy", 1.0),
        sample(5516, NPU, "Neural", 40.0),
        sample(100, NPU, "Neural", 0.0),
    ]
}

fn known() -> HashMap<String, Known> {
    let mut map = HashMap::new();
    map.insert(
        IGPU.to_owned(),
        Known {
            name: Some("Intel(R) Graphics".to_owned()),
            dedicated: Some(134_217_728),
            shared: Some(33_812_275_200),
            ..Known::default()
        },
    );
    map.insert(
        NPU.to_owned(),
        Known {
            name: Some("Intel(R) AI Boost".to_owned()),
            ..Known::default()
        },
    );
    map
}

fn memory() -> AdapterMem {
    AdapterMem {
        dedicated: vec![(IGPU.to_owned(), 60 * MIB)],
        shared: vec![(IGPU.to_owned(), 2_405_892_096), (NPU.to_owned(), 64 * MIB)],
    }
}

fn procmem() -> ProcMem {
    let mut mem = ProcMem::default();
    mem.add(100, IGPU, 0, 10 * MIB);
    mem.add(100, IGPU, 1, 20 * MIB);
    mem.add(100, NPU, 1, 12 * MIB);
    mem.add(5516, NPU, 1, 48 * MIB);
    mem.add(300, IGPU, 0, 12 * MIB);
    mem.add(301, IGPU, 0, MIB);
    mem
}

fn read(samples: Vec<EngineSample>, known: &HashMap<String, Known>) -> GpuNow {
    build(samples, &memory(), &procmem(), known, NOW)
}

#[test]
fn the_npu_is_split_out_of_the_graphics_totals() {
    let now = read(owner_samples(), &known());
    assert!((now.total_pct - 7.0).abs() < 0.01);
    assert!(now.engines.iter().all(|e| e.kind != "Neural"));
    assert_eq!(now.adapters.len(), 1);
    let igpu = &now.adapters[0];
    assert_eq!((igpu.kind, igpu.total_pct), (AdapterKind::Integrated, 7.0));
    assert!(igpu.engines.iter().all(|e| e.kind != "Neural"));
    let npu = now.npu.as_ref().expect("the NPU is reported");
    assert_eq!((npu.kind, npu.total_pct), (AdapterKind::Npu, 40.0));
    assert_eq!(npu.name.as_deref(), Some("Intel(R) AI Boost"));
    assert_eq!(npu.shared_used, Some(64 * MIB));
    assert!(now.per_pid.iter().all(|p| p.pid != 5516));
    assert_eq!(npu.procs[0].pid, 5516);
    assert!(now.offline.is_empty());
}

#[test]
fn the_npu_is_found_from_its_engines_when_nothing_else_is_known() {
    let now = read(owner_samples(), &HashMap::new());
    assert_eq!(now.npu.map(|n| n.total_pct), Some(40.0));
    assert!((now.total_pct - 7.0).abs() < 0.01);
}

#[test]
fn memory_is_attributed_per_adapter() {
    let now = read(owner_samples(), &known());
    let top = &now.per_pid[0];
    assert_eq!(top.pid, 100);
    // The 12 MiB on the NPU is not in the graphics total.
    assert_eq!(top.shared, Some(20 * MIB));
    assert_eq!(top.dedicated, Some(10 * MIB));
    let on_npu = &now.npu.unwrap().procs;
    let hundred = on_npu.iter().find(|p| p.pid == 100).unwrap();
    assert_eq!(hundred.shared, Some(12 * MIB));
    assert_eq!(hundred.dedicated, Some(0));
}

#[test]
fn a_process_with_memory_and_no_load_is_listed_last() {
    let now = read(owner_samples(), &known());
    let pids: Vec<u32> = now.adapters[0].procs.iter().map(|p| p.pid).collect();
    assert_eq!(pids, vec![100, 200, 300], "301 holds only 1 MiB");
    let last = now.adapters[0].procs.last().unwrap();
    assert_eq!((last.total_pct, last.dedicated), (0.0, Some(12 * MIB)));
    assert!(
        now.per_pid.iter().all(|p| p.pid != 300),
        "not in the totals list"
    );
}

#[test]
fn procs_are_capped_and_sorted_by_load_then_memory() {
    let mut mem = ProcMem::default();
    for pid in 1..=100_u32 {
        mem.add(pid, IGPU, 0, (u64::from(pid) + 10) * MIB);
    }
    let samples = vec![sample(7, IGPU, "3D", 5.0)];
    let procs = procs_for(&samples, &|l| l == IGPU, &mem);
    assert_eq!(procs.len(), MAX_PROCS);
    assert_eq!(procs[0].pid, 7, "load first");
    assert_eq!(procs[1].pid, 100, "then the most memory");
}

#[test]
fn the_basic_render_driver_is_hidden_unless_it_is_all_there_is() {
    let basic = |busy: f32| {
        let mut map = known();
        map.insert(
            BASIC.to_owned(),
            Known {
                name: Some("Microsoft Basic Render Driver".to_owned()),
                ..Known::default()
            },
        );
        let mut samples = owner_samples();
        samples.push(sample(9, BASIC, "3D", busy));
        read(samples, &map)
    };
    assert_eq!(basic(0.0).adapters.len(), 1);
    assert!(basic(0.0).adapters.iter().all(|a| a.issues.is_empty()));

    let mut map = HashMap::new();
    map.insert(
        BASIC.to_owned(),
        Known {
            name: Some("Microsoft Basic Render Driver".to_owned()),
            ..Known::default()
        },
    );
    let only = build(
        vec![sample(9, BASIC, "3D", 0.0)],
        &AdapterMem::default(),
        &ProcMem::default(),
        &map,
        NOW,
    );
    assert_eq!(only.adapters.len(), 1);
    assert_eq!(only.adapters[0].kind, AdapterKind::Software);
    assert_eq!(only.adapters[0].issues, vec![GpuIssue::BasicRenderOnly]);
    assert!(only.npu.is_none());
}

#[test]
fn split_and_npu_luids_partition_the_samples() {
    let samples = owner_samples();
    let npu = npu_luids(&samples, &HashMap::new());
    assert_eq!(npu.len(), 1);
    assert!(npu.contains(NPU));
    let (gpu, rest) = split(samples, &npu);
    assert_eq!((gpu.len(), rest.len()), (2, 2));
    let mut kinds = HashMap::new();
    kinds.insert(IGPU.to_owned(), AdapterKind::Npu);
    let forced = npu_luids(&owner_samples(), &kinds);
    assert!(forced.contains(IGPU), "the kernel's word counts");
}

#[test]
fn a_full_shared_pool_and_a_problem_code_become_issues() {
    let mut map = known();
    map.get_mut(IGPU).unwrap().problem = Some(43);
    let mem = AdapterMem {
        dedicated: Vec::new(),
        shared: vec![(IGPU.to_owned(), 31_000_000_000)],
    };
    let now = build(owner_samples(), &mem, &procmem(), &map, NOW);
    let issues = &now.adapters[0].issues;
    assert!(issues.contains(&GpuIssue::Problem { code: 43 }));
    assert!(
        issues
            .iter()
            .any(|i| matches!(i, GpuIssue::MemoryNearlyFull { .. }))
    );
}

#[test]
fn an_npu_stored_as_discrete_is_still_split_out_when_it_runs_neural_engines() {
    // Not paired through Plug and Play and idle when its kind was worked out: compute-only with
    // no engines gave Discrete. Once a process uses it, its Neural load must stay out of the GPU.
    let mut map = HashMap::new();
    map.insert(
        NPU.to_owned(),
        Known {
            dedicated: Some(0),
            shared: Some(16_000_000_000),
            kind: Some(AdapterKind::Discrete),
            ..Known::default()
        },
    );
    let mut samples = owner_samples();
    samples.retain(|s| s.luid == IGPU || s.pid == 5516);
    let now = read(samples, &map);
    assert!((now.total_pct - 7.0).abs() < 0.01);
    assert!(now.engines.iter().all(|e| e.kind != "Neural"));
    assert!(now.per_pid.iter().all(|p| p.pid != 5516));
    assert!(now.adapters.iter().all(|a| a.luid != NPU));
    let npu = now.npu.expect("the NPU is reported");
    assert_eq!((npu.kind, npu.total_pct), (AdapterKind::Npu, 40.0));
}

#[test]
fn an_idle_unnamed_npu_stays_reported_and_is_labelled_npu() {
    let mut map = HashMap::new();
    map.insert(
        NPU.to_owned(),
        Known {
            kind: Some(AdapterKind::Npu),
            ..Known::default()
        },
    );
    let mut samples = owner_samples();
    samples.retain(|s| s.luid == IGPU);
    let mem = AdapterMem {
        dedicated: Vec::new(),
        shared: vec![(NPU.to_owned(), 0)],
    };
    let now = build(samples, &mem, &ProcMem::default(), &map, NOW);
    let npu = now.npu.expect("an idle NPU is still there");
    assert_eq!(npu.short_name(), "NPU \u{2026}13E6");
}
