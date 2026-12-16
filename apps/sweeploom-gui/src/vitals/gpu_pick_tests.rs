use std::collections::{HashMap, VecDeque};

use sweeploom_hostperf::{AdapterKind, GpuAdapter};

use super::{mem_text, reported};
use crate::format::format_bytes;

fn adapter(luid: &str, kind: AdapterKind, pct: f32) -> GpuAdapter {
    GpuAdapter {
        luid: luid.into(),
        name: Some(format!("Adapter {luid}")),
        kind,
        total_pct: pct,
        shared_used: Some(2_405_892_096),
        shared_total: Some(33_812_275_200),
        dedicated_used: Some(1_288_490_189),
        dedicated_total: Some(8 << 30),
        ..GpuAdapter::default()
    }
}

fn lines(items: &[(&str, f32)]) -> HashMap<String, VecDeque<f32>> {
    items
        .iter()
        .map(|(luid, v)| ((*luid).to_owned(), VecDeque::from(vec![*v; 10])))
        .collect()
}

fn pick<'a>(a: &'a [GpuAdapter], l: &'a HashMap<String, VecDeque<f32>>) -> Option<&'a str> {
    reported(a, &|luid| l.get(luid)).map(|a| a.luid.as_str())
}

#[test]
fn a_single_igpu_is_reported() {
    let a = [adapter("a", AdapterKind::Integrated, 0.0)];
    assert_eq!(pick(&a, &HashMap::new()), Some("a"));
}

#[test]
fn the_busy_adapter_wins_over_an_idle_discrete_one() {
    let a = [
        adapter("igpu", AdapterKind::Integrated, 30.0),
        adapter("dgpu", AdapterKind::Discrete, 0.0),
    ];
    let l = lines(&[("igpu", 30.0), ("dgpu", 0.0)]);
    assert_eq!(pick(&a, &l), Some("igpu"));
}

#[test]
fn when_all_are_idle_the_discrete_one_is_reported() {
    let a = [
        adapter("igpu", AdapterKind::Integrated, 0.0),
        adapter("dgpu", AdapterKind::Discrete, 0.0),
    ];
    let l = lines(&[("igpu", 0.5), ("dgpu", 0.0)]);
    assert_eq!(pick(&a, &l), Some("dgpu"));
}

#[test]
fn software_and_npu_are_never_picked() {
    let a = [
        adapter("soft", AdapterKind::Software, 90.0),
        adapter("npu", AdapterKind::Npu, 80.0),
        adapter("igpu", AdapterKind::Integrated, 1.0),
    ];
    assert_eq!(pick(&a, &HashMap::new()), Some("igpu"));
    let only = [adapter("soft", AdapterKind::Software, 9.0)];
    assert_eq!(pick(&only, &HashMap::new()), None);
}

#[test]
fn memory_reads_by_pool() {
    assert_eq!(
        mem_text(&adapter("a", AdapterKind::Integrated, 0.0)),
        format!("{} shared", format_bytes(2_405_892_096))
    );
    assert_eq!(
        mem_text(&adapter("b", AdapterKind::Discrete, 0.0)),
        format!("{} VRAM", format_bytes(1_288_490_189))
    );
}
