//! Calls on the real machine. Tolerant: a build runner without a GPU, without D3DKMT exports or
//! without event log access still passes; only shapes and invariants are checked.

use std::time::{Duration, Instant};

use super::*;
use crate::gpu_kind::bits;
use crate::win::gpu::GpuReader;
use crate::win::tdr;

fn is_luid(text: &str) -> bool {
    let hex8 = |s: &str| s.len() == 8 && s.chars().all(|c| matches!(c, '0'..='9' | 'A'..='F'));
    text.strip_prefix("0x")
        .and_then(|rest| rest.split_once("_0x"))
        .is_some_and(|(high, low)| hex8(high) && hex8(low))
}

#[test]
fn kernel_adapters_have_counter_shaped_ids() {
    let Some(list) = kmt::adapters(&HashMap::new()) else {
        return;
    };
    for a in &list {
        assert!(is_luid(&a.luid), "{}", a.luid);
        if a.type_bits
            .is_some_and(|b| b & bits::HYBRID_INTEGRATED != 0)
        {
            assert!(a.shared.is_some_and(|s| s > 0), "{a:?}");
        }
    }
    // Cached adapters come back unchanged and in the same order.
    let cached: HashMap<String, KmtAdapter> =
        list.iter().map(|a| (a.luid.clone(), a.clone())).collect();
    let again = kmt::adapters(&cached).unwrap_or_default();
    let ids = |l: &[KmtAdapter]| l.iter().map(|a| a.luid.clone()).collect::<Vec<_>>();
    assert_eq!(ids(&again), ids(&list));
}

#[test]
fn plug_and_play_ids_start_with_an_enumerator() {
    for d in pnp::devices() {
        let (bus, rest) = d.id.split_once('\\').expect("an enumerator prefix");
        assert!(!bus.is_empty() && !rest.is_empty(), "{}", d.id);
        assert!(
            bus.chars().all(|c| c.is_ascii_alphanumeric() || c == '_'),
            "{}",
            d.id
        );
    }
}

#[test]
fn the_reset_log_answers_within_three_seconds() {
    let start = Instant::now();
    let mut worker = tdr::TdrWorker::default();
    let _ = worker.poll(start);
    while start.elapsed() < Duration::from_secs(3) {
        if worker.poll(Instant::now()).is_some() {
            break;
        }
        std::thread::sleep(Duration::from_millis(20));
    }
    // A machine whose log cannot be read gives none; either way nothing hangs or panics.
    let log = worker.poll(Instant::now()).copied();
    if let Some(log) = log {
        assert!(log.count <= 1000);
        assert!(log.count > 0 || log.last_unix.is_none());
    }
    assert!(start.elapsed() < Duration::from_secs(4));
}

#[test]
fn a_cache_with_no_counters_does_not_panic() {
    let mut cache = FactsCache::default();
    let first = cache.get(&[], &AdapterMem::default()).clone();
    let second = cache.get(&[], &AdapterMem::default()).clone();
    assert_eq!(first.by_luid.len(), second.by_luid.len());
}

/// `cargo test -p sweeploom-hostperf prints_this_machine_gpu -- --ignored --nocapture`
#[test]
#[ignore = "prints this machine's GPU facts; run by hand"]
fn prints_this_machine_gpu() {
    println!("kernel adapters: {:#?}", kmt::adapters(&HashMap::new()));
    println!("plug and play: {:#?}", pnp::devices());
    println!("event log: {:?}", tdr::query());
    let mut reader = GpuReader::new();
    let _ = reader.read();
    std::thread::sleep(Duration::from_secs(1));
    let now = reader.read();
    println!("reading: {now:#?}");
    let mut took = Vec::new();
    for _ in 0..20 {
        std::thread::sleep(Duration::from_millis(100));
        let start = Instant::now();
        let _ = reader.read();
        took.push(start.elapsed());
    }
    let mean = took.iter().sum::<Duration>() / 20;
    println!("read(): mean {mean:?} over 20, max {:?}", took.iter().max());
    let mut cache = FactsCache::default();
    let samples = Vec::new();
    let mem = AdapterMem::default();
    let _ = cache.get(&samples, &mem);
    let start = Instant::now();
    for _ in 0..20 {
        let _ = cache.get(&samples, &mem);
    }
    println!(
        "facts cache, steady state: {:?} per call",
        start.elapsed() / 20
    );
}
