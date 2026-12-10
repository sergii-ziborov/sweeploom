use std::time::Duration;

use sweeploom_core::ProcessSnapshot;

use crate::watch::allow::{Identity, group};
use crate::watch::finding::{FRESH, ODD, escalate};
use crate::watch::fixtures::{Bench, Build, at, demo, proc};
use crate::watch::memory::{ExeMeta, Memory, ms};
use crate::watch::places::{Places, canon_str, normalize_versions, parent};
use crate::watch::procs::{Proc, Procs};
use crate::watch::types::Severity;

fn one(process: ProcessSnapshot, mem: &mut Memory) -> Proc {
    let procs = Procs::build(&[process], &Places::demo(), mem, u32::MAX, at(0));
    procs.list[0].clone()
}

fn verified(proc: &Proc) -> bool {
    matches!(proc.ident, Identity::Verified(_))
}

#[test]
fn installed_per_user_apps_are_verified_and_not_odd() {
    let mut mem = Memory::default();
    let onedrive = one(
        proc(
            1,
            "OneDrive.exe",
            Some(r"%L%\Microsoft\OneDrive\OneDrive.exe"),
        ),
        &mut mem,
    );
    assert!(verified(&onedrive) && onedrive.is(group::SYNC_BACKUP) && !onedrive.odd);
    let code = one(
        proc(
            2,
            "Code.exe",
            Some(r"%L%\Programs\Microsoft VS Code\Code.exe"),
        ),
        &mut mem,
    );
    assert!(verified(&code) && !code.odd);
    let discord = one(
        proc(
            3,
            "Discord.exe",
            Some(r"%L%\Discord\app-1.0.9172\Discord.exe"),
        ),
        &mut mem,
    );
    assert!(verified(&discord) && !discord.odd && !discord.fresh);
    let python = one(
        proc(
            4,
            "python.exe",
            Some(r"%L%\Programs\Python\Python312\python.exe"),
        ),
        &mut mem,
    );
    assert!(python.is(group::INTERPRETER));
}

#[test]
fn an_unreadable_exe_is_unverified_and_never_escalated() {
    let mut mem = Memory::default();
    let hidden = one(proc(1, "svchost.exe", None), &mut mem);
    assert!(matches!(hidden.ident, Identity::Unverified));
    assert!(!hidden.system && !hidden.odd && !hidden.fresh);
    let mut odd = hidden.clone();
    odd.odd = true;
    odd.fresh = true;
    assert_eq!(
        escalate(Severity::Low, &odd, &mem, at(0), ODD | FRESH),
        Severity::Low
    );
}

#[test]
fn defender_and_windows_binaries_are_system_by_path() {
    let mut mem = Memory::default();
    let defender =
        r"C:\ProgramData\Microsoft\Windows Defender\Platform\4.18.24090.11-0\MsMpEng.exe";
    assert!(one(proc(1, "MsMpEng.exe", Some(defender)), &mut mem).system);
    assert!(
        one(
            proc(2, "svchost.exe", Some(r"C:\Windows\System32\svchost.exe")),
            &mut mem
        )
        .system
    );
    let fake = one(proc(3, "svchost.exe", Some(r"%R%\svchost.exe")), &mut mem);
    assert!(!fake.system && !verified(&fake));
}

#[test]
fn a_known_name_in_the_wrong_folder_is_plain_and_a_masquerade() {
    let mut mem = Memory::default();
    let python = one(proc(1, "python.exe", Some(r"%R%\x\python.exe")), &mut mem);
    assert!(matches!(python.ident, Identity::Plain));
    let mut bench = Bench::new();
    bench.sample(0, &[proc(1, "python.exe", Some(r"%R%\x\python.exe"))]);
    assert_eq!(bench.fired("app.masquerade"), Some(Severity::High));
}

fn canon(path: &str) -> String {
    canon_str(&demo(path), true)
}

#[test]
fn fresh_needs_a_new_file_a_new_sighting_and_a_new_product() {
    let now_ms = ms(at(0));
    let exe = r"%L%\Acme\app-2.0.0\acme.exe";
    let created = |mem: &mut Memory| {
        let meta = ExeMeta {
            created_ms: Some(now_ms - 60_000),
            exists: Some(true),
            sibling: false,
            checked_ms: now_ms,
        };
        mem.meta.insert(canon(exe), meta);
    };
    let mut mem = Memory::default();
    created(&mut mem);
    assert!(
        one(proc(1, "acme.exe", Some(exe)), &mut mem).fresh,
        "brand new product"
    );

    let mut updated = Memory::default();
    created(&mut updated);
    let product = normalize_versions(parent(&canon(r"%L%\Acme\app-1.0.0\acme.exe"), '\\'), '\\');
    let ten_days = Duration::from_secs(10 * 86_400);
    updated.products.insert(product, ms(at(0) - ten_days));
    assert!(
        !one(proc(1, "acme.exe", Some(exe)), &mut updated).fresh,
        "an update of a known product"
    );

    let mut unknown_age = Memory::default();
    assert!(
        !one(proc(1, "acme.exe", Some(exe)), &mut unknown_age).fresh,
        "creation time not looked up yet"
    );
}

#[test]
fn sweeploom_and_its_children_are_excluded() {
    let me = proc(50, "sweeploom-gui.exe", Some(r"~\tools\sweeploom-gui.exe"));
    let child = proc(51, "cmd.exe", Some(r"C:\Windows\System32\cmd.exe")).child_of(&me);
    let grandchild = proc(
        52,
        "powershell.exe",
        Some(r"C:\Windows\System32\WindowsPowerShell\v1.0\powershell.exe"),
    )
    .child_of(&child)
    .cmd("powershell -w hidden -enc SQBFAFgAIAAoAGkAdwByACAAaAB0AHQAcAA6AC8ALwB4ACkA");
    let other = proc(53, "notepad.exe", Some(r"C:\Windows\System32\notepad.exe"));
    let procs = Procs::build(
        &[me, child, grandchild, other],
        &Places::demo(),
        &mut Memory::default(),
        50,
        at(0),
    );
    let names: Vec<&str> = procs.list.iter().map(|p| p.name.as_str()).collect();
    assert_eq!(names, vec!["notepad.exe"]);
}

#[test]
fn developer_copies_of_known_names_are_not_masquerades() {
    let cases = [
        proc(
            1,
            "python.exe",
            Some(r"%L%\pypoetry\Cache\virtualenvs\app-x1-py3.12\Scripts\python.exe"),
        ),
        proc(
            2,
            "python.exe",
            Some(r"~\.cache\pre-commit\repo1\py_env-python3\Scripts\python.exe"),
        ),
        proc(
            3,
            "chrome.exe",
            Some(r"%L%\ms-playwright\chromium-1140\chrome-win\chrome.exe"),
        ),
        proc(
            4,
            "chrome.exe",
            Some(r"~\.cache\puppeteer\chrome\win64-131.0\chrome-win64\chrome.exe"),
        ),
        proc(
            5,
            "firefox.exe",
            Some(r"%L%\ms-playwright\firefox-1466\firefox\firefox.exe"),
        ),
    ];
    for case in cases {
        let name = case.name.clone();
        let mut bench = Bench::new();
        bench.sample(0, &[case]);
        assert_eq!(bench.fired("app.masquerade"), None, "{name}");
    }
}
