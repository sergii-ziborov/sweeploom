use sweeploom_hostperf::fake::FakeSource;
use sweeploom_hostperf::{
    AdapterKind, DriverInfo, GpuAdapter, GpuNow, HostSource, Want, problem_text,
};

use super::super::gpu_apps::names;
use super::{
    Device, device_name, devices, driver_text, engine_rows, issue_count, kind_word, mem_long,
};
use crate::app::for_tests;
use crate::format::format_bytes;
use crate::theme::Tone;

fn reading(problems: bool) -> GpuNow {
    let mut source = FakeSource::new(1);
    if problems {
        source = source.with_gpu_problems();
    }
    let want = Want {
        gpu: true,
        mem_detail: false,
        cpu_detail: false,
    };
    let _ = source.read(want);
    source.read(want).gpu.expect("the fake has a GPU")
}

#[test]
fn memory_reads_in_the_pool_that_counts() {
    let g = reading(false);
    let igpu = &g.adapters[0];
    assert_eq!(igpu.kind, AdapterKind::Integrated);
    assert_eq!(
        mem_long(igpu),
        format!(
            "{} of {} shared",
            format_bytes(2_405_892_096),
            format_bytes(igpu.shared_total.expect("a pool size"))
        )
    );
    let dgpu = &g.adapters[1];
    assert!(
        mem_long(dgpu).ends_with(&format!("of {} VRAM", format_bytes(8 << 30))),
        "{}",
        mem_long(dgpu)
    );
    assert_eq!(mem_long(&GpuAdapter::default()), "\u{2014}");
}

#[test]
fn a_driver_reads_as_version_month_and_brand() {
    let d = DriverInfo {
        version: Some("32.0.101.8991".into()),
        date: Some((2026, 8, 24)),
        provider: Some("Intel Corporation".into()),
    };
    assert_eq!(
        driver_text(&d),
        "32.0.101.8991 \u{b7} Aug 2026 \u{b7} Intel"
    );
    assert_eq!(driver_text(&DriverInfo::default()), "\u{2014}");
    let no_date = DriverInfo {
        version: Some("1.0".into()),
        ..DriverInfo::default()
    };
    assert_eq!(driver_text(&no_date), "1.0");
}

#[test]
fn the_strip_lists_gpus_then_the_npu_then_devices_that_do_not_work() {
    let g = reading(true);
    let list = devices(&g);
    let words: Vec<_> = list.iter().map(kind_word).collect();
    assert_eq!(words, ["Integrated", "Discrete", "NPU", "Not working"]);
    assert_eq!(device_name(&list[3]), "RTX 4060");
    let plain = reading(false);
    assert_eq!(devices(&plain).len(), 3);
}

fn fact_of<'a>(
    rows: &'a [super::super::kit::Fact],
    label: &str,
) -> Option<&'a super::super::kit::Fact> {
    rows.iter().find(|r| r.label == label)
}

#[test]
fn engines_has_a_block_per_adapter_with_driver_and_problems() {
    let app = for_tests();
    let g = reading(false);
    let rows = engine_rows(&app, &g, &names(&app));
    let groups: Vec<_> = rows
        .iter()
        .filter(|r| r.value.is_empty() && r.help.is_empty())
        .map(|r| r.label.as_str())
        .collect();
    assert_eq!(groups.len(), 2, "{groups:?}");
    assert!(groups[0].contains("Integrated") && groups[1].contains("Discrete"));
    assert!(rows.iter().all(|r| !r.label.contains("Neural")));
    let reset = fact_of(&rows, "Problem").expect("the discrete GPU reset its driver");
    assert_eq!(reset.tone, Tone::Caution);
    assert!(
        reset.help.contains("Driver reset 2 times in 30 days"),
        "{}",
        reset.help
    );
    let driver = fact_of(&rows, "Driver").expect("a driver row");
    assert_eq!(driver.value, "32.0.101.8991");
    assert!(driver.help.contains("Aug 2026"));
    assert!(fact_of(&rows, "Set aside at boot").is_some());
    assert!(fact_of(&rows, "Shared memory").is_some());
}

#[test]
fn a_device_that_does_not_work_gets_a_block_with_its_problem() {
    let app = for_tests();
    let g = reading(true);
    let rows = engine_rows(&app, &g, &names(&app));
    let at = rows
        .iter()
        .position(|r| r.label == "RTX 4060 \u{b7} not working")
        .expect("a block for the stopped card");
    let problem = rows[at..]
        .iter()
        .find(|r| r.label == "Problem")
        .expect("its problem");
    assert_eq!(problem.tone, Tone::Warn);
    assert!(problem.help.contains(&problem_text(43)));
    assert!(problem.help.contains("code 43"));
}

#[test]
fn issues_count_over_every_device_and_the_nearly_full_pool_shows() {
    let app = for_tests();
    let calm = reading(false);
    assert_eq!(issue_count(&app, &calm), 1, "one reset");
    let sick = reading(true);
    assert_eq!(
        issue_count(&app, &sick),
        3,
        "a reset, a nearly full pool and a stopped card"
    );
    let npu = Device {
        a: sick.npu.as_ref().expect("an NPU"),
        offline: false,
    };
    assert!(super::issues_of(&app, &npu).is_empty());
}

#[test]
fn the_fake_still_names_real_processes_after_adopting_pids() {
    let mut app = crate::chrome::layout_fixtures::busy_app(16);
    let pids = super::super::fake::biggest_pids(&app);
    app.vitals.adopt_pids(&pids);
    let g = app
        .vitals
        .latest()
        .and_then(|n| n.reading.gpu.clone())
        .expect("a GPU reading");
    let known = names(&app);
    let npu = g.npu.expect("an NPU");
    assert!(npu.procs.iter().all(|p| known.contains_key(&p.pid)));
    assert!(
        g.adapters
            .iter()
            .flat_map(|a| &a.procs)
            .all(|p| known.contains_key(&p.pid))
    );
}

#[test]
fn engines_lists_a_stopped_npu_but_not_a_running_one() {
    let app = for_tests();
    let mut g = reading(false);
    assert!(
        engine_rows(&app, &g, &names(&app))
            .iter()
            .all(|r| !r.label.contains("not working"))
    );
    g.offline.push(GpuAdapter {
        name: Some("Intel(R) AI Boost".into()),
        kind: AdapterKind::Npu,
        issues: vec![sweeploom_hostperf::GpuIssue::Problem { code: 10 }],
        ..GpuAdapter::default()
    });
    let rows = engine_rows(&app, &g, &names(&app));
    assert!(
        rows.iter()
            .any(|r| r.label == "Intel AI Boost \u{b7} not working")
    );
}

#[test]
fn the_sub_line_of_a_driver_leaves_out_the_version() {
    use super::driver_sub;
    let d = DriverInfo {
        version: Some("32.0.100.5540".into()),
        date: Some((2026, 8, 3)),
        provider: Some("Intel Corporation".into()),
    };
    assert_eq!(driver_sub(&d), "Aug 2026 \u{b7} Intel");
    let only_version = DriverInfo {
        version: Some("1.0".into()),
        ..DriverInfo::default()
    };
    assert_eq!(driver_sub(&only_version), "");
    assert_eq!(driver_sub(&DriverInfo::default()), "");
}
