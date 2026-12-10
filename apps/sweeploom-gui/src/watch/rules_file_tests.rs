use sweeploom_core::ProcessSnapshot;
use sweeploom_procio::OpenFile;

use crate::watch::fixtures::{Bench, Build, held_files, hit, hold, out, proc};
use crate::watch::types::Severity;

const UNKNOWN: &str = r"C:\Program Files\Unknown\unknown.exe";
const LOGIN_DATA: &str = r"%L%\Google\Chrome\User Data\Default\Login Data";
const METAMASK: &str = r"%L%\Google\Chrome\User Data\Default\Local Extension Settings\nkbihfbeogaeaoehlefnkodbefgpgknn\000003.log";

fn holding(process: ProcessSnapshot, files: Vec<OpenFile>) -> Bench {
    let mut bench = Bench::with(held_files, Default::default);
    hold(process.pid, files);
    bench.sample(0, &[process]);
    bench.files(0);
    bench
}

fn fired(process: ProcessSnapshot, path: &str, rule: &str) -> Option<Severity> {
    holding(process, vec![hit(path, false)]).fired(rule)
}

#[test]
fn browser_secrets_fire_for_an_unexpected_holder() {
    let bench = holding(
        proc(10, "unknown.exe", Some(UNKNOWN)),
        vec![hit(LOGIN_DATA, false)],
    );
    assert_eq!(bench.fired("file.browser_secrets"), Some(Severity::High));
    let alert = bench.alerts("file.browser_secrets")[0];
    assert_eq!(
        alert.title,
        "unknown.exe had Chrome's saved-login database open"
    );
    assert!(alert.path.is_some());
}

#[test]
fn browser_secrets_stay_quiet_for_browsers_updaters_backups_and_self() {
    let cases = [
        proc(
            10,
            "chrome.exe",
            Some(r"C:\Program Files\Google\Chrome\Application\chrome.exe"),
        ),
        proc(
            12,
            "bztransmit64.exe",
            Some(r"C:\Program Files\Backblaze\bztransmit64.exe"),
        ),
    ];
    for case in cases {
        let name = case.name.clone();
        assert_eq!(
            fired(case, LOGIN_DATA, "file.browser_secrets"),
            None,
            "{name}"
        );
    }
    // A vendor folder in the path is not trust: only browsers and sync clients read the stores.
    for (pid, exe) in [
        (
            11,
            r"C:\Program Files (x86)\Google\GoogleUpdater\131.0.6778.0\updater.exe",
        ),
        (13, r"%L%\Google\x\updater.exe"),
        (14, r"%L%\Programs\Google\node.exe"),
    ] {
        let name = exe.rsplit('\\').next().unwrap_or(exe);
        assert_eq!(
            fired(
                proc(pid, name, Some(exe)),
                LOGIN_DATA,
                "file.browser_secrets"
            ),
            Some(Severity::High),
            "{exe}"
        );
    }
    let mut bench = Bench::with(held_files, Default::default);
    bench.watch.set_self_pid(10);
    hold(10, vec![hit(LOGIN_DATA, false)]);
    bench.sample(
        0,
        &[proc(
            10,
            "sweeploom-gui.exe",
            Some(r"~\tools\sweeploom-gui.exe"),
        )],
    );
    bench.files(0);
    assert_eq!(bench.fired("file.browser_secrets"), None);
}

#[test]
fn ssh_keys_escalate_from_odd_places_and_skip_ssh_tools() {
    let python = proc(10, "python.exe", Some(r"~\Downloads\python.exe"));
    assert_eq!(
        fired(python, r"~\.ssh\id_ed25519", "file.ssh_keys"),
        Some(Severity::High)
    );
    let plain = proc(10, "unknown.exe", Some(UNKNOWN));
    assert_eq!(
        fired(plain, r"~\.ssh\id_ed25519", "file.ssh_keys"),
        Some(Severity::Medium)
    );
    let git = proc(11, "git.exe", Some(r"C:\Program Files\Git\cmd\git.exe"));
    assert_eq!(fired(git, r"~\.ssh\id_ed25519", "file.ssh_keys"), None);
    let public = proc(12, "unknown.exe", Some(UNKNOWN));
    assert_eq!(
        fired(public, r"~\.ssh\id_ed25519.pub", "file.ssh_keys"),
        None
    );
}

#[test]
fn cloud_creds_fire_for_unknown_holders_only() {
    let unknown = proc(10, "unknown.exe", Some(UNKNOWN));
    assert_eq!(
        fired(unknown, r"~\.aws\credentials", "file.cloud_creds"),
        Some(Severity::Medium)
    );
    let cases = [
        proc(
            11,
            "aws.exe",
            Some(r"C:\Program Files\Amazon\AWSCLIV2\aws.exe"),
        ),
        proc(
            12,
            "terraform.exe",
            Some(r"C:\Program Files\Terraform\terraform.exe"),
        ),
        proc(
            13,
            "python.exe",
            Some(r"C:\Program Files\Python312\python.exe"),
        )
        .cmd(r"python.exe ~\scripts\deploy.py"),
    ];
    for case in cases {
        let name = case.name.clone();
        assert_eq!(
            fired(case, r"~\.aws\credentials", "file.cloud_creds"),
            None,
            "{name}"
        );
    }
}

#[test]
fn password_databases_fire_for_editors_and_any_reader_of_the_vault() {
    let notepad = || {
        let exe =
            r"C:\Program Files\WindowsApps\Microsoft.WindowsNotepad_11.2410\Notepad\Notepad.exe";
        proc(10, "Notepad.exe", Some(exe))
    };
    assert_eq!(
        fired(notepad(), r"~\Documents\vault.kdbx", "file.password_db"),
        Some(Severity::High)
    );
    let vault = r"%R%\SweepLoom\vault.slv.json";
    assert_eq!(
        fired(notepad(), vault, "file.password_db"),
        Some(Severity::High)
    );
    let keepass = proc(
        11,
        "KeePassXC.exe",
        Some(r"C:\Program Files\KeePassXC\KeePassXC.exe"),
    );
    assert_eq!(
        fired(keepass, r"~\Documents\vault.kdbx", "file.password_db"),
        None
    );
    let onedrive = proc(
        12,
        "OneDrive.exe",
        Some(r"%L%\Microsoft\OneDrive\OneDrive.exe"),
    );
    assert_eq!(
        fired(onedrive, r"~\Documents\vault.kdbx", "file.password_db"),
        None
    );
}

#[test]
fn wallets_fire_for_strangers_but_not_wallet_apps_or_their_browser() {
    let unknown = || proc(10, "unknown.exe", Some(UNKNOWN));
    assert_eq!(
        fired(unknown(), r"%R%\Bitcoin\wallet.dat", "file.wallet"),
        Some(Severity::High)
    );
    assert_eq!(
        fired(unknown(), METAMASK, "file.wallet"),
        Some(Severity::High)
    );
    let chrome = proc(
        11,
        "chrome.exe",
        Some(r"C:\Program Files\Google\Chrome\Application\chrome.exe"),
    );
    assert_eq!(fired(chrome, METAMASK, "file.wallet"), None);
    let exodus = proc(12, "Exodus.exe", Some(r"%L%\exodus\app-24.1.0\Exodus.exe"));
    assert_eq!(
        fired(exodus, r"%R%\Exodus\exodus.wallet\seed.seco", "file.wallet"),
        None
    );
}

const NODE: &str = r"C:\Program Files\nodejs\node.exe";

#[test]
fn install_scripts_holding_secrets_fire_and_rise_with_a_public_flow() {
    let script = || {
        proc(10, "node.exe", Some(NODE)).cmd(r"node.exe ~\src\app\node_modules\evil\postinstall.js")
    };
    assert_eq!(
        fired(script(), r"~\.ssh\id_rsa", "file.install_script"),
        Some(Severity::Medium)
    );
    let online = script().flows(vec![out(50000, "203.0.113.7:443", "")]);
    let bench = holding(online, vec![hit(r"~\.ssh\id_rsa", false)]);
    assert_eq!(bench.fired("file.install_script"), Some(Severity::High));
    assert_eq!(
        bench.fired("file.ssh_keys"),
        None,
        "the install-script finding replaces it"
    );
}

#[test]
fn package_managers_and_plain_installs_are_not_install_scripts() {
    let npm = proc(10, "node.exe", Some(NODE))
        .cmd(r"node.exe C:\Program Files\nodejs\node_modules\npm\bin\npm-cli.js install");
    let bench = holding(npm, vec![hit(r"~\.npmrc", false)]);
    assert_eq!(bench.fired("file.install_script"), None);
    assert_eq!(bench.fired("file.cloud_creds"), None);
    let pip = proc(
        11,
        "python.exe",
        Some(r"C:\Program Files\Python312\python.exe"),
    )
    .cmd(r"python.exe -m pip install requests C:\Program Files\Python312\Lib\site-packages\pip");
    let bench = holding(
        pip,
        vec![hit(r"C:\Program Files\Python312\Lib\site.py", false)],
    );
    let files = crate::watch::Family::Files;
    assert!(
        bench
            .watch
            .book
            .alerts
            .iter()
            .all(|alert| alert.rule.family != files)
    );
}

#[test]
fn bundled_ssh_and_global_cli_tools_are_expected_readers() {
    let desktop = proc(
        10,
        "ssh.exe",
        Some(r"%L%\GitHubDesktop\app-3.4.9\resources\app\git\usr\bin\ssh.exe"),
    );
    assert_eq!(fired(desktop, r"~\.ssh\id_ed25519", "file.ssh_keys"), None);
    let cdk = || {
        proc(11, "node.exe", Some(NODE))
            .cmd(r"node.exe %R%\npm\node_modules\aws-cdk\bin\cdk deploy")
    };
    assert_eq!(
        fired(cdk(), r"~\.aws\credentials", "file.install_script"),
        None
    );
    assert_eq!(
        fired(cdk(), r"~\.aws\credentials", "file.cloud_creds"),
        None
    );
}
