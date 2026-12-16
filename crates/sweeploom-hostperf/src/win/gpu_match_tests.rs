use std::collections::HashMap;

use super::*;
use crate::win::calc::EngineSample;
use crate::win::gpu_build::{self, AdapterMem};
use crate::win::gpu_split::ProcMem;

const IGPU: &str = "0x00000000_0x00010F0B";
const NPU: &str = "0x00000000_0x000113E6";
const BASIC: &str = "0x00000000_0x0001135D";
const SHARED: u64 = 33_812_275_200;
const RESERVED: u64 = 134_217_728;
const IGPU_ID: &str = r"PCI\VEN_8086&DEV_7D41&SUBSYS_233E17AA&REV_00\3&11583659&0&10";
const NPU_ID: &str = r"PCI\VEN_8086&DEV_7D1D&SUBSYS_233E17AA&REV_05\3&11583659&0&58";

fn kmt(luid: &str, bits: u32, ids: Option<(u32, u32, u32)>, ded: u64) -> KmtAdapter {
    KmtAdapter {
        luid: luid.to_owned(),
        type_bits: Some(bits),
        ven: ids.map(|i| i.0),
        dev: ids.map(|i| i.1),
        subsys: ids.map(|i| i.2),
        dedicated: Some(ded),
        shared: Some(SHARED),
    }
}

fn dev(id: &str, accelerator: bool, name: &str, version: &str) -> PnpDevice {
    let (ven, dev, subsys) = pci_ids(id);
    PnpDevice {
        id: id.to_owned(),
        accelerator,
        ven,
        dev,
        subsys,
        name: Some(name.to_owned()),
        driver: DriverInfo {
            version: Some(version.to_owned()),
            date: Some((2026, 8, 24)),
            provider: Some("Intel Corporation".to_owned()),
        },
        problem: None,
    }
}

type Engines = HashMap<String, Vec<String>>;

/// The owner's laptop: an Intel iGPU, the Intel NPU and the Basic Render Driver.
fn owner() -> (
    Vec<KmtAdapter>,
    Vec<PnpDevice>,
    HashMap<String, Known>,
    Engines,
) {
    let ids = |d| Some((0x8086, d, 0x233E_17AA));
    let kmt = vec![
        kmt(IGPU, 0x232B, ids(0x7D41), RESERVED),
        kmt(NPU, 0x2901, ids(0x7D1D), 0),
        kmt(BASIC, 0x105, Some((0x1414, 0x8C, 0)), 0),
    ];
    let pnp = vec![
        dev(IGPU_ID, false, "Intel(R) Graphics", "32.0.101.8991"),
        dev(NPU_ID, true, "Intel(R) AI Boost", "32.0.100.5540"),
    ];
    let named = |name: &str| Known {
        name: Some(name.to_owned()),
        dedicated: Some(RESERVED),
        shared: Some(SHARED),
        ..Known::default()
    };
    let registry = HashMap::from([
        (IGPU.to_owned(), named("Intel(R) Graphics")),
        (BASIC.to_owned(), named("Microsoft Basic Render Driver")),
    ]);
    let kinds = |list: &[&str]| list.iter().map(|k| (*k).to_owned()).collect::<Vec<_>>();
    let engines = HashMap::from([
        (IGPU.to_owned(), kinds(&["3D", "Copy", "VideoDecode"])),
        (NPU.to_owned(), kinds(&["Neural"])),
        (BASIC.to_owned(), kinds(&["3D"])),
    ]);
    (kmt, pnp, registry, engines)
}

#[test]
fn pci_ids_come_out_of_instance_ids() {
    assert_eq!(
        pci_ids(IGPU_ID),
        (Some(0x8086), Some(0x7D41), Some(0x233E_17AA))
    );
    assert_eq!(
        pci_ids(&IGPU_ID.to_ascii_lowercase()),
        (Some(0x8086), Some(0x7D41), Some(0x233E_17AA))
    );
    assert_eq!(pci_ids(r"ROOT\BasicDisplay\0000"), (None, None, None));
    assert_eq!(
        pci_ids(r"ACPI\VEN_INTC&DEV_1234\0"),
        (None, Some(0x1234), None)
    );
    assert_eq!(pci_ids(r"PCI\VEN_10DE&DEV_28"), (Some(0x10DE), None, None));
}

#[test]
fn texts_and_lists_are_read() {
    assert_eq!(
        desc_text("@oem5.inf,%npu_7d1d_w11_26100%;Intel(R) AI Boost"),
        "Intel(R) AI Boost"
    );
    assert_eq!(desc_text("Plain name"), "Plain name");
    let units: Vec<u16> = "A\\1\0B\\2\0\0junk".encode_utf16().collect();
    assert_eq!(multi_sz(&units), vec!["A\\1".to_owned(), "B\\2".to_owned()]);
    assert!(multi_sz(&[0, 0]).is_empty());
}

#[test]
fn the_owners_adapters_get_kind_name_and_driver() {
    let (kmt, pnp, registry, engines) = owner();
    let facts = match_facts(&kmt, &pnp, &registry, &engines);
    let igpu = &facts.by_luid[IGPU];
    assert_eq!(igpu.kind, Some(AdapterKind::Integrated));
    assert_eq!(igpu.name.as_deref(), Some("Intel(R) Graphics"));
    assert_eq!(igpu.dedicated, Some(RESERVED));
    assert_eq!(igpu.driver.version.as_deref(), Some("32.0.101.8991"));
    assert_eq!(igpu.pnp_id.as_deref(), Some(IGPU_ID));
    let npu = &facts.by_luid[NPU];
    assert_eq!(npu.kind, Some(AdapterKind::Npu));
    assert_eq!(npu.name.as_deref(), Some("Intel(R) AI Boost"));
    assert_eq!(npu.dedicated, None, "a zero size is no size");
    assert_eq!(npu.shared, Some(SHARED));
    assert_eq!(npu.driver.version.as_deref(), Some("32.0.100.5540"));
    let basic = &facts.by_luid[BASIC];
    assert_eq!(basic.kind, Some(AdapterKind::Software));
    assert_eq!(basic.pnp_id, None);
    assert!(facts.offline.is_empty());
}

#[test]
fn the_owners_reading_lists_the_igpu_and_the_npu_apart() {
    let (kmt, pnp, registry, engines) = owner();
    let facts = match_facts(&kmt, &pnp, &registry, &engines);
    let sample = |luid: &str, kind: &str, pct: f32| EngineSample {
        pid: 4242,
        luid: luid.to_owned(),
        kind: kind.to_owned(),
        pct,
    };
    let samples = vec![
        sample(IGPU, "3D", 7.0),
        sample(NPU, "Neural", 40.0),
        sample(BASIC, "3D", 0.0),
    ];
    let mem = AdapterMem {
        dedicated: vec![(IGPU.to_owned(), 0), (NPU.to_owned(), 0)],
        shared: vec![(IGPU.to_owned(), 2_405_892_096), (NPU.to_owned(), 8192)],
    };
    let mut now = gpu_build::build(samples, &mem, &ProcMem::default(), &facts.by_luid, 0);
    finish(&mut now, &facts);
    assert_eq!(now.adapters.len(), 1, "{:?}", now.adapters);
    let igpu = &now.adapters[0];
    assert_eq!(igpu.kind, AdapterKind::Integrated);
    assert_eq!(igpu.memory().used, Some(2_405_892_096));
    assert!(now.engines.iter().all(|e| e.kind != "Neural"));
    let npu = now.npu.expect("the NPU");
    assert_eq!(npu.name.as_deref(), Some("Intel(R) AI Boost"));
    assert_eq!(npu.kind, AdapterKind::Npu);
    assert!(now.offline.is_empty());
}

#[test]
fn equal_ids_pair_in_order_and_a_missing_subsystem_still_pairs() {
    let ids = Some((0x10DE, 0x2882, 0x1234_1043));
    let kmt = vec![
        kmt("0x00000000_0x00000001", 0x3, ids, 8 << 30),
        kmt("0x00000000_0x00000002", 0x3, ids, 8 << 30),
        kmt(
            "0x00000000_0x00000003",
            0x3,
            Some((0x1002, 0x744C, 0)),
            8 << 30,
        ),
    ];
    let card = r"PCI\VEN_10DE&DEV_2882&SUBSYS_12341043&REV_A1\4&1";
    let pnp = vec![
        dev(card, false, "first", "1"),
        dev(&card.replace("4&1", "4&2"), false, "second", "2"),
        dev(
            r"PCI\VEN_1002&DEV_744C&SUBSYS_0E3B1002&REV_C8\6&1",
            false,
            "amd",
            "3",
        ),
    ];
    let facts = match_facts(&kmt, &pnp, &HashMap::new(), &HashMap::new());
    let driver = |l: &str| facts.by_luid[l].driver.version.clone().unwrap_or_default();
    assert_eq!(driver("0x00000000_0x00000001"), "1");
    assert_eq!(driver("0x00000000_0x00000002"), "2");
    assert_eq!(driver("0x00000000_0x00000003"), "3");
    assert_eq!(
        facts.by_luid["0x00000000_0x00000001"].kind,
        Some(AdapterKind::Discrete)
    );
}

#[test]
fn a_lone_accelerator_goes_to_the_lone_neural_adapter() {
    let engines = HashMap::from([
        (NPU.to_owned(), vec!["Neural".to_owned()]),
        (IGPU.to_owned(), vec!["3D".to_owned()]),
    ]);
    let acpi = dev(r"ACPI\INTC1085\0", true, "AI Boost", "9");
    // Listed by the kernel as compute-only, without PCI ids.
    let k = vec![kmt(NPU, 0x2901, None, 0)];
    let facts = match_facts(&k, std::slice::from_ref(&acpi), &HashMap::new(), &engines);
    assert_eq!(facts.by_luid[NPU].name.as_deref(), Some("AI Boost"));
    assert_eq!(facts.by_luid[NPU].kind, Some(AdapterKind::Npu));
    // Not listed by the kernel at all (no EnumAdapters3).
    let facts = match_facts(&[], std::slice::from_ref(&acpi), &HashMap::new(), &engines);
    assert_eq!(facts.by_luid[NPU].kind, Some(AdapterKind::Npu));
    assert_eq!(
        facts.by_luid[IGPU].kind, None,
        "nothing known: the counters decide"
    );
    // Two accelerators: no guess.
    let two = [acpi.clone(), dev(r"ACPI\OTHER\0", true, "Other", "1")];
    let facts = match_facts(&[], &two, &HashMap::new(), &engines);
    assert_eq!(facts.by_luid[NPU].name, None);
}

#[test]
fn a_device_with_a_problem_and_no_adapter_is_offline() {
    let mut broken = dev(
        r"PCI\VEN_10DE&DEV_28E0&SUBSYS_0B1E1028&REV_A1\4&9",
        false,
        "NVIDIA GeForce RTX 4060",
        "1",
    );
    broken.problem = Some(43);
    let fine_igpu = dev(IGPU_ID, false, "Intel(R) Graphics", "2");
    let k = vec![kmt(
        IGPU,
        0x232B,
        Some((0x8086, 0x7D41, 0x233E_17AA)),
        RESERVED,
    )];
    let facts = match_facts(&k, &[fine_igpu, broken], &HashMap::new(), &HashMap::new());
    assert_eq!(facts.offline.len(), 1);
    let off = &facts.offline[0];
    assert!(off.luid.is_empty());
    assert_eq!(off.name.as_deref(), Some("NVIDIA GeForce RTX 4060"));
    assert_eq!(off.issues, vec![GpuIssue::Problem { code: 43 }]);
    assert!(off.pnp_id.is_some());
}

fn reading(kinds: &[AdapterKind]) -> GpuNow {
    GpuNow {
        adapters: kinds
            .iter()
            .map(|k| GpuAdapter {
                kind: *k,
                ..GpuAdapter::default()
            })
            .collect(),
        ..GpuNow::default()
    }
}

#[test]
fn resets_go_to_the_one_gpu_or_the_first_discrete_one() {
    let facts = |count| Facts {
        resets: Some(ResetLog {
            count,
            last_unix: Some(1_000),
        }),
        offline: vec![GpuAdapter::default()],
        ..Facts::default()
    };
    let reset = GpuIssue::Resets {
        count: 2,
        last_unix: 1_000,
    };
    let mut one = reading(&[AdapterKind::Software, AdapterKind::Integrated]);
    finish(&mut one, &facts(2));
    assert_eq!(one.adapters[1].issues, vec![reset.clone()]);
    assert!(one.adapters[0].issues.is_empty());
    assert_eq!(one.offline.len(), 1);
    let mut two = reading(&[AdapterKind::Integrated, AdapterKind::Discrete]);
    finish(&mut two, &facts(2));
    assert!(two.adapters[0].issues.is_empty());
    assert_eq!(two.adapters[1].issues, vec![reset]);
    let mut none = reading(&[AdapterKind::Integrated]);
    finish(&mut none, &facts(0));
    assert!(none.adapters[0].issues.is_empty());
}
