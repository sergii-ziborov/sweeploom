use sweeploom_network::NameSource;

use crate::watch::fixtures::{Bench, Build, listen, out, proc};
use crate::watch::types::Severity;

const CERTUTIL: &str = r"C:\Windows\System32\certutil.exe";
const UNKNOWN: &str = r"C:\Program Files\Unknown\unknown.exe";

fn once(processes: &[sweeploom_core::ProcessSnapshot]) -> Bench {
    let mut bench = Bench::new();
    bench.sample(0, &[]);
    bench.sample(5, processes);
    bench
}

#[test]
fn lolbin_fires_for_system_tools_with_public_flows() {
    let certutil =
        proc(10, "certutil.exe", Some(CERTUTIL)).flows(vec![out(50000, "203.0.113.5:443", "")]);
    assert_eq!(once(&[certutil]).fired("net.lolbin"), Some(Severity::High));
    let ps = proc(
        11,
        "powershell.exe",
        Some(r"C:\Windows\System32\WindowsPowerShell\v1.0\powershell.exe"),
    )
    .flows(vec![out(50001, "203.0.113.6:443", "example.com")]);
    assert_eq!(once(&[ps]).fired("net.lolbin"), Some(Severity::Low));
}

#[test]
fn lolbin_stays_quiet_for_benign_forms_and_private_targets() {
    let dav = proc(10, "rundll32.exe", Some(r"C:\Windows\System32\rundll32.exe"))
        .cmd(r"C:\Windows\System32\rundll32.exe C:\Windows\system32\davclnt.dll,DavSetCookie x https://org.sharepoint.com")
        .flows(vec![out(50000, "203.0.113.5:443", "org.sharepoint.com")]);
    assert_eq!(once(&[dav]).fired("net.lolbin"), None);
    for remote in ["127.0.0.1:443", "192.168.1.10:443"] {
        let local = proc(10, "certutil.exe", Some(CERTUTIL)).flows(vec![out(50000, remote, "")]);
        assert_eq!(once(&[local]).fired("net.lolbin"), None, "{remote}");
    }
    let copied = proc(10, "certutil.exe", Some(r"~\Downloads\certutil.exe")).flows(vec![out(
        50000,
        "203.0.113.5:443",
        "",
    )]);
    let bench = once(&[copied]);
    assert_eq!(bench.fired("net.lolbin"), None);
    assert_eq!(bench.fired("app.masquerade"), Some(Severity::High));
    let mut other = Bench::new();
    other.watch.places.windows = false;
    let certutil =
        proc(10, "certutil.exe", Some(CERTUTIL)).flows(vec![out(50000, "203.0.113.5:443", "")]);
    other.sample(0, &[]);
    other.sample(5, &[certutil]);
    assert_eq!(other.fired("net.lolbin"), None);
}

fn raw(exe: &str, remote: &str, until: u64) -> Bench {
    let mut bench = Bench::new();
    let name = exe.rsplit('\\').next().unwrap_or(exe);
    let unknown = proc(10, name, Some(exe)).flows(vec![out(50000, remote, "")]);
    bench.run(0, until, &[unknown]);
    bench
}

#[test]
fn raw_ip_fires_low_after_a_minute_and_never_escalates() {
    assert_eq!(
        raw(UNKNOWN, "198.51.100.9:8443", 60).fired("net.raw_ip"),
        Some(Severity::Low)
    );
    let downloads = raw(r"~\Downloads\unknown.exe", "198.51.100.9:8443", 60);
    assert_eq!(downloads.fired("net.raw_ip"), Some(Severity::Low));
    let alert = &raw(UNKNOWN, "198.51.100.9:8443", 60).alerts("net.raw_ip")[0].evidence[0]
        .text
        .clone();
    assert!(alert.contains("seen in samples 5 s apart"), "{alert}");
}

#[test]
fn raw_ip_stays_quiet_for_young_named_and_common_flows() {
    assert_eq!(
        raw(UNKNOWN, "198.51.100.9:8443", 20).fired("net.raw_ip"),
        None
    );
    assert_eq!(
        raw(UNKNOWN, "198.51.100.9:443", 60).fired("net.raw_ip"),
        None
    );
    assert_eq!(
        raw(UNKNOWN, "198.51.100.9:3478", 60).fired("net.raw_ip"),
        None
    );
    let steam = raw(
        r"C:\Program Files (x86)\Steam\steam.exe",
        "198.51.100.9:27030",
        60,
    );
    assert_eq!(steam.fired("net.raw_ip"), None);
    let mut tailscale = Bench::new();
    let vpn = proc(
        10,
        "tailscaled.exe",
        Some(r"C:\Program Files\Tailscale\tailscaled.exe"),
    )
    .flows(vec![out(50000, "198.51.100.9:41641", "")]);
    tailscale.run(0, 60, &[vpn]);
    assert_eq!(tailscale.fired("net.raw_ip"), None);
    let mut named = Bench::new();
    named.watch.set_names(|_| NameSource::ReverseDns);
    let unknown =
        proc(10, "unknown.exe", Some(UNKNOWN)).flows(vec![out(50000, "198.51.100.9:8443", "")]);
    named.run(0, 60, &[unknown]);
    assert_eq!(named.fired("net.raw_ip"), None);
}

#[test]
fn listen_any_fires_for_new_programs_and_admin_ports() {
    let dropped =
        proc(10, "tool.exe", Some(r"~\Downloads\tool.exe")).flows(vec![listen("0.0.0.0:7777")]);
    assert_eq!(
        once(&[dropped]).fired("net.listen_any"),
        Some(Severity::Medium)
    );
    let rdp = proc(11, "agent.exe", Some(r"C:\Program Files\Agent\agent.exe"))
        .flows(vec![listen("0.0.0.0:3389")]);
    assert_eq!(once(&[rdp]).fired("net.listen_any"), Some(Severity::Medium));
}

#[test]
fn elevated_programs_are_judged_by_name_except_windows_services() {
    // No readable exe: an administrator process. An unknown name on an admin
    // port is still reported; the Windows services that own those ports are not.
    let implant = proc(10, "implant.exe", None).flows(vec![listen("0.0.0.0:3389")]);
    assert_eq!(
        once(&[implant]).fired("net.listen_any"),
        Some(Severity::Medium)
    );
    for name in ["svchost.exe", "System", "sshd.exe"] {
        let service = proc(11, name, None).flows(vec![listen("0.0.0.0:3389")]);
        assert_eq!(once(&[service]).fired("net.listen_any"), None, "{name}");
    }
    let mshta = proc(12, "mshta.exe", None).flows(vec![out(50000, "203.0.113.1:443", "x.example")]);
    assert_eq!(once(&[mshta]).fired("net.lolbin"), Some(Severity::High));
}

#[test]
fn a_freshly_built_program_is_not_a_new_program_listening() {
    // `go run` output in the Go build cache, new on every run.
    let built = proc(
        10,
        "main.exe",
        Some(r"%L%\Temp\go-build123456\b001\exe\main.exe"),
    )
    .flows(vec![listen("0.0.0.0:8080")]);
    let mut bench = Bench::new();
    bench.watch.mem_mut().meta.insert(
        crate::watch::places::canon_str(
            &crate::watch::fixtures::demo(r"%L%\Temp\go-build123456\b001\exe\main.exe"),
            true,
        ),
        crate::watch::memory::ExeMeta {
            created_ms: Some(crate::watch::memory::ms(crate::watch::fixtures::at(0))),
            exists: Some(true),
            sibling: false,
            checked_ms: 0,
        },
    );
    bench.sample(0, &[built]);
    assert_eq!(bench.fired("net.listen_any"), None);
}

#[test]
fn listen_any_stays_quiet_for_dev_servers_docker_loopback_and_sshd() {
    let cases = [
        proc(10, "node.exe", Some(r"C:\Program Files\nodejs\node.exe"))
            .flows(vec![listen("0.0.0.0:5173")]),
        proc(
            11,
            "com.docker.backend.exe",
            Some(r"C:\Program Files\Docker\Docker\resources\com.docker.backend.exe"),
        )
        .flows(vec![listen("0.0.0.0:5900")]),
        proc(12, "tool.exe", Some(r"~\Downloads\tool.exe")).flows(vec![listen("127.0.0.1:7777")]),
        proc(
            13,
            "sshd.exe",
            Some(r"C:\Windows\System32\OpenSSH\sshd.exe"),
        )
        .flows(vec![listen("0.0.0.0:22")]),
        proc(
            14,
            "Discord.exe",
            Some(r"%L%\Discord\app-1.0.9\Discord.exe"),
        )
        .flows(vec![listen("0.0.0.0:6463")]),
    ];
    for case in cases {
        let name = case.name.clone();
        assert_eq!(once(&[case]).fired("net.listen_any"), None, "{name}");
    }
}

#[test]
fn odd_port_fires_for_attack_tool_ports() {
    let unknown =
        proc(10, "unknown.exe", Some(UNKNOWN)).flows(vec![out(50000, "203.0.113.1:4444", "")]);
    assert_eq!(
        once(&[unknown]).fired("net.odd_port"),
        Some(Severity::Medium)
    );
    let tor = proc(
        11,
        "tor.exe",
        Some(r"~\Desktop\Tor Browser\Browser\TorBrowser\Tor\tor.exe"),
    )
    .flows(vec![out(50001, "203.0.113.2:9001", "")]);
    let bench = once(&[tor]);
    assert_eq!(bench.fired("net.odd_port"), Some(Severity::Low));
    assert_eq!(bench.alerts("net.odd_port")[0].title, "Tor in use");
}

#[test]
fn odd_port_stays_quiet_for_loopback_and_adb() {
    let local =
        proc(10, "unknown.exe", Some(UNKNOWN)).flows(vec![out(50000, "127.0.0.1:4444", "")]);
    assert_eq!(once(&[local]).fired("net.odd_port"), None);
    let adb = proc(
        11,
        "adb.exe",
        Some(r"%L%\Android\Sdk\platform-tools\adb.exe"),
    )
    .flows(vec![out(50001, "203.0.113.3:5555", "")]);
    assert_eq!(once(&[adb]).fired("net.odd_port"), None);
}

#[test]
fn tunnel_fires_for_tunnel_tools_and_remote_forwards() {
    let ngrok =
        proc(10, "ngrok.exe", Some(r"C:\Program Files\ngrok\ngrok.exe")).cmd("ngrok http 3000");
    assert_eq!(once(&[ngrok]).fired("net.tunnel"), Some(Severity::Low));
    let cloudflared = proc(11, "cloudflared.exe", Some(r"~\Downloads\cloudflared.exe"));
    assert_eq!(
        once(&[cloudflared]).fired("net.tunnel"),
        Some(Severity::Medium)
    );
    let ssh = proc(12, "ssh.exe", Some(r"C:\Windows\System32\OpenSSH\ssh.exe"))
        .cmd("ssh -R 9000:localhost:3000 host");
    assert_eq!(once(&[ssh]).fired("net.tunnel"), Some(Severity::Low));
}

#[test]
fn tunnel_stays_quiet_for_plain_ssh_and_tor_browser() {
    let ssh =
        proc(12, "ssh.exe", Some(r"C:\Windows\System32\OpenSSH\ssh.exe")).cmd("ssh -p 2222 host");
    assert_eq!(once(&[ssh]).fired("net.tunnel"), None);
    let tor = proc(
        11,
        "tor.exe",
        Some(r"~\Desktop\Tor Browser\Browser\TorBrowser\Tor\tor.exe"),
    );
    assert_eq!(once(&[tor]).fired("net.tunnel"), None);
}
