//! `app.usb_exec` through a fake drive probe (`sweeploom-devices` answers Unsupported, as the P0
//! stubs do, so the own classification is used).

use std::io;
use std::sync::Arc;

use sweeploom_core::ProcessSnapshot;
use sweeploom_watchos::drive::{DriveFacts, DriveKind};

use super::super::super::fixtures::{Build, at, proc};
use super::super::super::memory::Memory;
use super::super::drives::Probe;
use super::*;

/// `E:` is a USB stick, everything else a fixed disk. Portable apps are signed.
pub(in super::super) struct FakeProbe;

impl Probe for FakeProbe {
    fn devices(&self, _: &Path) -> io::Result<bool> {
        Err(io::ErrorKind::Unsupported.into())
    }
    fn classify(&self, root: &Path) -> io::Result<DriveFacts> {
        let stick = root
            .to_string_lossy()
            .to_ascii_lowercase()
            .starts_with("e:");
        Ok(DriveFacts {
            root: root.to_path_buf(),
            kind: if stick {
                DriveKind::Removable
            } else {
                DriveKind::Fixed
            },
            volume: VolumeId {
                serial: Some(0x1234),
                label: "KINGSTON".into(),
                size: 1 << 34,
            },
            bus: stick.then_some("usb"),
        })
    }
    fn signature(&self, exe: &Path) -> Signature {
        let text = exe.to_string_lossy().to_ascii_lowercase();
        if text.contains("portableapps") {
            Signature::Valid
        } else if text.contains("bad") {
            Signature::Invalid
        } else {
            Signature::Unsigned
        }
    }
    fn mask(&self) -> u32 {
        0
    }
}

struct Rig {
    usb: Usb,
    drives: Drives,
    mem: Memory,
}

impl Rig {
    fn new() -> Self {
        Self {
            usb: Usb::default(),
            drives: Drives::new(Arc::new(FakeProbe), true),
            mem: Memory::default(),
        }
    }

    /// Sample a few times at `secs`, letting the inline drive job answer in between.
    fn run(&mut self, secs: u64, processes: &[ProcessSnapshot]) -> Vec<Finding> {
        let places = Places::demo();
        let procs = Procs::build(processes, &places, &mut self.mem, 0, at(secs));
        let argv: HashMap<ProcessKey, &[String]> = processes
            .iter()
            .map(|p| (p.key, p.command.as_slice()))
            .collect();
        let look = Look {
            now: at(secs),
            procs: &procs,
            places: &places,
            argv: &argv,
        };
        let mut out = Vec::new();
        for _ in 0..4 {
            out.extend(self.usb.sample(&look, &mut self.drives));
            self.drives.tick(at(secs));
            self.drives.tick(at(secs));
        }
        out
    }
}

#[test]
fn the_first_sighting_fires_and_a_second_run_of_the_same_file_is_silent() {
    let mut rig = Rig::new();
    let tool = proc(10, "tool.exe", Some(r"E:\tools\tool.exe"));
    let found = rig.run(0, std::slice::from_ref(&tool));
    assert_eq!(found.len(), 1, "{found:?}");
    let first = &found[0];
    assert_eq!(
        (first.rule, first.severity),
        ("app.usb_exec", Severity::Medium)
    );
    let bus = if cfg!(target_os = "macos") {
        "external drive"
    } else {
        "USB"
    };
    assert!(
        first.title.contains(&format!(
            "started from a removable drive (E: 'KINGSTON', {bus})"
        )),
        "{}",
        first.title
    );
    assert!(!first.key.is_empty() && rig.usb.seen.len() == 1);
    assert!(
        rig.run(5, &[tool]).is_empty(),
        "the same process is judged once"
    );
    let again = proc(11, "tool.exe", Some(r"E:\tools\tool.exe"));
    assert!(
        rig.run(60, &[again]).is_empty(),
        "a later run of the same file is silent"
    );
    let other = proc(12, "else.exe", Some(r"E:\tools\else.exe"));
    assert_eq!(rig.run(70, &[other]).len(), 1);
    let fixed = proc(13, "app.exe", Some(r"D:\apps\app.exe"));
    assert!(
        rig.run(80, &[fixed]).is_empty(),
        "a fixed disk is not removable"
    );
    rig.usb.clear();
    assert!(rig.usb.seen.is_empty());
}

#[test]
fn a_script_host_running_a_script_from_the_stick_is_high() {
    let mut rig = Rig::new();
    let host = proc(20, "wscript.exe", Some(r"C:\Windows\System32\wscript.exe"))
        .cmd(r"wscript.exe //B E:\setup\run.js");
    let found = rig.run(0, &[host]);
    assert_eq!(found.len(), 1, "{found:?}");
    assert_eq!(found[0].severity, Severity::High);
    assert!(found[0].text.contains("a script on"), "{}", found[0].text);
    assert_eq!(
        script_arg("cmd", &["cmd".into(), "/C".into(), "x.bat".into()]),
        Some(PathBuf::from("x.bat"))
    );
    assert_eq!(
        script_arg("java", &["java".into(), "-jar".into(), "a.jar".into()]),
        Some(PathBuf::from("a.jar"))
    );
    assert_eq!(
        script_arg("notepad", &["notepad".into(), "a.txt".into()]),
        None
    );
}

#[test]
fn signatures_set_the_severity_and_unverified_is_never_escalated() {
    let mut rig = Rig::new();
    let portable = proc(30, "app.exe", Some(r"E:\PortableApps\App\app.exe"));
    assert_eq!(rig.run(0, &[portable])[0].severity, Severity::Low);
    let bad = proc(31, "bad.exe", Some(r"E:\bad.exe"));
    assert_eq!(rig.run(10, &[bad])[0].severity, Severity::High);
    let hidden = proc(32, "hidden.exe", None).cmd(r"wscript.exe E:\x.js");
    let mut host = hidden.clone();
    host.name = "wscript.exe".into();
    let found = rig.run(20, &[host]);
    assert_eq!(
        found.first().map(|f| f.severity),
        Some(Severity::Medium),
        "{found:?}"
    );
}

#[test]
fn keys_hash_the_volume_and_the_path_below_the_root() {
    let id = VolumeId {
        serial: Some(7),
        label: "A".into(),
        size: 1,
    };
    let a = sighting_key(Some(&id), "e:", r"e:\x\y.exe");
    let b = sighting_key(Some(&id), "f:", r"f:\x\y.exe");
    assert_eq!(a, b, "the same stick under another letter is the same file");
    assert_ne!(a, sighting_key(None, "e:", r"e:\x\y.exe"));
    assert_eq!(a.len(), 16);
    assert_ne!(fnv(&[b"ab", b"c"]), fnv(&[b"a", b"bc"]));
}
