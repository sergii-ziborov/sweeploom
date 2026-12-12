use sweeploom_core::{ProcessSnapshot, SessionKind};

use super::super::session_lookup::ProcessIndex;
use super::super::session_roles::members;
use super::super::session_roles::tests::{process, session};
use super::order;
use crate::sort::{Col, Sort};

fn sample() -> Vec<ProcessSnapshot> {
    let mut gpu = process(30, "msedge.exe", &["msedge.exe", "--type=gpu-process"], 300);
    gpu.cpu_percent = 9.0;
    let mut tab = process(10, "msedge.exe", &["msedge.exe", "--type=renderer"], 100);
    tab.cpu_percent = 2.0;
    let mut main = process(20, "msedge.exe", &["msedge.exe"], 200);
    main.cpu_percent = 5.0;
    vec![main, gpu, tab]
}

fn pids(all: &[ProcessSnapshot], sort: Sort) -> Vec<u32> {
    let session = session(SessionKind::Browser, all);
    let index = ProcessIndex::new(all);
    let list = members(&session, &index);
    order(&list, sort)
        .into_iter()
        .map(|at| list[at].process.pid)
        .collect()
}

#[test]
fn memory_sorts_largest_first_by_default_and_flips() {
    let all = sample();
    assert_eq!(pids(&all, Sort::size_desc()), [30, 20, 10]);
    let up = Sort {
        col: Col::Size,
        desc: false,
    };
    assert_eq!(pids(&all, up), [10, 20, 30]);
}

#[test]
fn pid_cpu_role_and_start_sort() {
    let all = sample();
    let by = |col, desc| pids(&all, Sort { col, desc });
    assert_eq!(by(Col::Pid, false), [10, 20, 30]);
    assert_eq!(by(Col::Cpu, true), [30, 20, 10]);
    // Browser, GPU, Renderer (site unknown) in alphabetical order.
    assert_eq!(by(Col::Status, false), [20, 30, 10]);
    // Started follows the pid in the test builder: the newest first when descending.
    assert_eq!(by(Col::Started, true), [30, 20, 10]);
}
