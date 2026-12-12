//! Every operation on a scratch VHDX, each planned, re-checked, decided and run exactly as
//! the helper does (`helper::prepare_local` + `helper::execute_local`). It also proves the
//! Rust disk id and the PowerShell prologue agree (risk R2), that the prologue refuses a
//! moved target, and that the lock guard refuses a volume in use.
//!
//! Ignored by default. Run on an elevated prompt with `SWEEPLOOM_DISK_VHDX_TEST=1`:
//! `cargo test -p sweeploom-disks --test vhdx_ops -- --ignored`.
//!
//! Sizes follow the bounds of section 7.2 (a shrink keeps at least used + 1 GiB), so the new
//! volume is 1.5 GiB, the shrink goes to 1.25 GiB and the extend grows it back by 256 MiB.

mod common;

#[test]
#[ignore = "changes a scratch VHDX; run elevated with SWEEPLOOM_DISK_VHDX_TEST=1"]
fn operations_on_a_scratch_vhdx() {
    #[cfg(windows)]
    on_windows::run();
}

#[cfg(windows)]
mod on_windows {
    use std::sync::atomic::AtomicBool;

    use sweeploom_disks::helper::{execute_local, prepare_local};
    use sweeploom_disks::win::ps::{self, PsLine};
    use sweeploom_disks::win::ps_scripts;
    use sweeploom_disks::{
        DiskSnapshot, Extent, FsChoice, OpEvent, OpKind, OpRequest, OptimizeMode, RepairMode, Rule,
        Target, fingerprint, plan, protocol,
    };

    use super::common::{Scratch, wanted};

    const MIB: u64 = 1 << 20;

    fn now_ms() -> u64 {
        std::time::SystemTime::now()
            .duration_since(std::time::UNIX_EPOCH)
            .map_or(0, |d| d.as_millis() as u64)
    }

    fn snapshot(scratch: &Scratch) -> DiskSnapshot {
        let snap = sweeploom_disks::win::read::snapshot().expect("snapshot");
        scratch.guard(&snap);
        snap
    }

    /// A request for `op` on `target`, as the GUI would send it after planning.
    fn request(snap: &DiskSnapshot, op: &OpKind, target: &Target) -> OpRequest {
        let plan = plan::plan(snap, op, target, None).expect("plan");
        let id = protocol::new_id();
        OpRequest {
            v: protocol::VERSION,
            pipe: protocol::pipe_name(&id),
            id,
            op: plan.op.clone(),
            target: plan.target.clone(),
            fingerprint: plan.fingerprint.clone(),
            token: plan.token.clone().unwrap_or_default(),
            issued_ms: now_ms(),
            client_sid: "S-1-5-18".into(),
            client_pid: std::process::id(),
        }
    }

    /// Re-check and run `request`; the result event and the log.
    fn run_request(request: &OpRequest) -> (OpEvent, Vec<OpEvent>) {
        let prepared = prepare_local(request).expect("the helper's re-check");
        let mut log = Vec::new();
        let result = execute_local(
            &prepared,
            &mut |event| log.push(event),
            &AtomicBool::new(false),
        );
        (result, log)
    }

    /// Plan, re-check, decide and run `op` on `pick`'s target; the snapshot afterwards.
    /// Asserts success and that the fingerprint the helper reported is the new layout's.
    fn step(
        scratch: &Scratch,
        make: impl Fn(&DiskSnapshot, &Target) -> OpKind,
        pick: impl Fn(&DiskSnapshot) -> Target,
    ) -> DiskSnapshot {
        let snap = snapshot(scratch);
        let target = pick(&snap);
        let op = make(&snap, &target);
        let before = fingerprint::of_disk(disk_of(&snap, scratch.number));
        let (result, log) = run_request(&request(&snap, &op, &target));
        let OpEvent::Done {
            ok,
            text,
            fingerprint_after,
            ..
        } = result
        else {
            panic!("{op:?}: {result:?} after {log:?}");
        };
        assert!(ok, "{op:?}: {text} after {log:?}");
        let after = snapshot(scratch);
        let now = fingerprint::of_disk(disk_of(&after, scratch.number));
        assert_eq!(fingerprint_after, Some(now.clone()), "{op:?}");
        let changes_layout = !matches!(
            op,
            OpKind::Check | OpKind::Repair { .. } | OpKind::Optimize { .. }
        );
        assert_eq!(before != now, changes_layout, "{op:?} fingerprint");
        after
    }

    fn disk_of(snap: &DiskSnapshot, number: u32) -> &sweeploom_disks::Disk {
        snap.disks
            .iter()
            .find(|d| d.id.number == number)
            .expect("disk")
    }

    fn volume_target(snap: &DiskSnapshot, number: u32) -> Target {
        let disk = disk_of(snap, number);
        let part = disk
            .partitions
            .iter()
            .find(|p| p.volume.is_some())
            .expect("a volume");
        Target {
            disk: disk.id.clone(),
            extent: part.extent,
            volume: part.volume.as_ref().map(|v| v.id.clone()),
        }
    }

    /// A letter no volume and no network drive uses.
    fn free_letter(snap: &DiskSnapshot) -> char {
        plan::free_letters(snap)
            .into_iter()
            .rev()
            .find(|l| !std::path::Path::new(&format!("{l}:\\")).exists())
            .expect("a free drive letter")
    }

    /// R2: the template side normalizes the disk id the way the IOCTL read does.
    fn ids_agree(scratch: &Scratch) {
        let snap = snapshot(scratch);
        let disk = disk_of(&snap, scratch.number);
        let env = sweeploom_disks::helper::execute::base_env(disk, None);
        let script = [
            ps_scripts::STRICT,
            ps_scripts::DISK_PROLOGUE,
            "Emit @{ kind = 'id'; id = $id }\n",
        ]
        .concat();
        let mut seen = None;
        ps::run(
            &script,
            &env,
            std::time::Duration::from_secs(60),
            &AtomicBool::new(false),
            &mut |line| {
                if let PsLine::Event(value) = line {
                    seen = value.get("id").and_then(|v| v.as_str()).map(str::to_owned);
                }
            },
        )
        .expect("the prologue accepts the Rust disk id");
        assert_eq!(seen.as_deref(), Some(disk.id.unique.as_str()));
    }

    /// The prologue refuses a target whose offset is wrong, even past `decide`.
    fn prologue_refuses_a_moved_target(scratch: &Scratch) {
        let snap = snapshot(scratch);
        let target = volume_target(&snap, scratch.number);
        let op = OpKind::SetLabel {
            label: "MOVED".into(),
        };
        let mut prepared = prepare_local(&request(&snap, &op, &target)).expect("re-check");
        prepared.request.target.extent.offset += MIB;
        let result = execute_local(&prepared, &mut |_| {}, &AtomicBool::new(false));
        let OpEvent::Done { ok, text, .. } = result else {
            panic!("{result:?}");
        };
        assert!(!ok && text.contains("partition moved"), "{text}");
    }

    /// With a file open on the volume, Delete is refused by the lock guard.
    fn delete_refused_while_in_use(scratch: &Scratch, letter: char) {
        let path = format!("{letter}:\\busy.txt");
        let file = std::fs::File::create(&path).expect("a file on the scratch volume");
        let snap = snapshot(scratch);
        let target = volume_target(&snap, scratch.number);
        let (result, _) = run_request(&request(&snap, &OpKind::Delete, &target));
        assert!(
            matches!(&result, OpEvent::Blocked(block) if block.rule == Rule::InUse),
            "{result:?}"
        );
        drop(file);
        let _ = std::fs::remove_file(&path);
    }

    fn initialize(number: u32) {
        let script = format!("Initialize-Disk -Number {number} -PartitionStyle GPT");
        let root = std::env::var_os("SystemRoot").unwrap_or_else(|| "C:\\Windows".into());
        let exe =
            std::path::Path::new(&root).join("System32\\WindowsPowerShell\\v1.0\\powershell.exe");
        let status = std::process::Command::new(exe)
            .args(["-NoProfile", "-NonInteractive", "-Command", &script])
            .status()
            .expect("powershell");
        assert!(status.success(), "Initialize-Disk");
    }

    pub(super) fn run() {
        if !wanted() {
            return;
        }
        let scratch = Scratch::new();
        let number = scratch.number;
        initialize(number);
        ids_agree(&scratch);
        let first = free_letter(&snapshot(&scratch));
        let at = |s: &DiskSnapshot| volume_target(s, number);
        step(
            &scratch,
            |_, target| OpKind::NewVolume {
                extent: Extent::new(target.extent.offset, 1536 * MIB),
                fs: FsChoice::Ntfs,
                label: "SLTEST".into(),
                letter: Some(first),
            },
            |snap| {
                let disk = disk_of(snap, number);
                let gap = *disk.free.iter().max_by_key(|g| g.size).expect("free space");
                Target {
                    disk: disk.id.clone(),
                    extent: gap,
                    volume: None,
                }
            },
        );
        step(
            &scratch,
            |_, _| OpKind::SetLabel {
                label: "SLTEST2".into(),
            },
            at,
        );
        let snap = snapshot(&scratch);
        let second = free_letter(&snap);
        step(
            &scratch,
            |_, _| OpKind::SetLetter {
                letter: Some(second),
            },
            at,
        );
        step(&scratch, |_, _| OpKind::Check, at);
        let spot_fix = RepairMode::SpotFix;
        step(&scratch, |_, _| OpKind::Repair { mode: spot_fix }, at);
        let analyze = OptimizeMode::Analyze;
        step(&scratch, |_, _| OpKind::Optimize { mode: analyze }, at);
        step(
            &scratch,
            |_, _| OpKind::Resize {
                new_size: 1280 * MIB,
            },
            at,
        );
        step(
            &scratch,
            |_, _| OpKind::Resize {
                new_size: 1536 * MIB,
            },
            at,
        );
        prologue_refuses_a_moved_target(&scratch);
        step(
            &scratch,
            |_, _| OpKind::Format {
                fs: FsChoice::ExFat,
                label: "SLTEST3".into(),
                quick: true,
                unit: None,
            },
            at,
        );
        delete_refused_while_in_use(&scratch, second);
        let after = step(&scratch, |_, _| OpKind::Delete, at);
        assert!(
            disk_of(&after, number)
                .partitions
                .iter()
                .all(|p| p.volume.is_none())
        );
        drop(scratch);
    }
}
