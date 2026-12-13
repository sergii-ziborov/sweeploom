//! A believable set of listeners and firewall rules for the shot tour and the
//! tests. Nothing here touches a real process or the real firewall.

use std::path::PathBuf;
use std::sync::Arc;
use std::time::{Duration, SystemTime, UNIX_EPOCH};

use sweeploom_core::{NetProto, ProcessKey, ProcessSafetyClass};
use sweeploom_network::{Firewall, WinPolicy};

use super::Fake;
use super::row::Input;

/// One demo process and the sockets it holds.
struct Demo {
    pid: u32,
    name: &'static str,
    class: ProcessSafetyClass,
    /// Program image, when the demo reads it.
    exe: Option<String>,
    services: &'static [&'static str],
}

fn demo(
    pid: u32,
    name: &'static str,
    class: ProcessSafetyClass,
    services: &'static [&'static str],
) -> Demo {
    let dir = if name == "svchost.exe" {
        r"C:\Windows\System32"
    } else {
        r"C:\Program Files\Demo"
    };
    Demo {
        pid,
        name,
        class,
        exe: Some(format!(r"{dir}\{name}")),
        services,
    }
}
fn socket(demo: &Demo, proto: NetProto, addr: &str, port: u16, minutes: u64, pre: bool) -> Input {
    let now = SystemTime::now();
    Input {
        owner: ProcessKey::new(
            demo.pid,
            Some(UNIX_EPOCH + Duration::from_secs(1_700_000_000 + u64::from(demo.pid))),
        ),
        pid: demo.pid,
        process: demo.name.to_owned(),
        exe: demo.exe.as_ref().map(PathBuf::from),
        class: demo.class,
        services: demo.services.iter().map(|s| (*s).to_owned()).collect(),
        proto,
        addr: addr.parse().expect("a demo address"),
        port,
        first_seen: now - Duration::from_secs(minutes * 60),
        preexisting: pre,
        connections: 0,
    }
}

const RULES: &[&str] = &[
    "v2.31|Action=Allow|Active=TRUE|Dir=In|Protocol=6|LPort=5173|Name=Node.js JavaScript Runtime|",
    "v2.31|Action=Allow|Active=TRUE|Dir=In|Protocol=6|LPort=135|Name=COM+ Network Access (DCOM-In)|",
    "v2.31|Action=Allow|Active=TRUE|Dir=In|Protocol=6|LPort=3389|Name=Remote Desktop - User Mode (TCP-In)|",
    "v2.31|Action=Allow|Active=TRUE|Dir=In|Protocol=6|LPort=445|App=System|RA4=LocalSubnet|RA6=LocalSubnet|Name=File and Printer Sharing (SMB-In)|",
    "v2.31|Action=Allow|Active=TRUE|Dir=In|Protocol=17|LPort=5353|RA4=LocalSubnet|Name=mDNS (UDP-In)|",
    r"v2.31|Action=Allow|Active=TRUE|Dir=In|Protocol=6|Profile=Private|App=C:\Python312\python.exe|Name=Python (private networks)|",
    r"v2.31|Action=Block|Active=TRUE|Dir=In|Protocol=6|Profile=Public|App=C:\Python312\python.exe|Name=Python (public networks)|",
    "v2.31|Action=Allow|Active=TRUE|Dir=In|Protocol=6|LPort=7070|Name=AnyDesk|",
    "v2.31|Action=Block|Active=TRUE|Dir=In|Protocol=6|LPort=8888|Name=Block Jupyter inbound|",
];

/// A development machine with a mix of local, LAN and open ports.
pub(crate) fn fake() -> Fake {
    let node = demo(4242, "node.exe", ProcessSafetyClass::DevServer, &[]);
    // The kernel has no image path: rules name it App=System.
    let system = Demo {
        exe: None,
        ..demo(4, "System", ProcessSafetyClass::SystemCritical, &[])
    };
    let rpc = demo(
        1180,
        "svchost.exe",
        ProcessSafetyClass::SystemService,
        &["RpcSs"],
    );
    let rdp = demo(
        1760,
        "svchost.exe",
        ProcessSafetyClass::SystemService,
        &["TermService", "UmRdpService"],
    );
    let dns = demo(
        1420,
        "svchost.exe",
        ProcessSafetyClass::SystemService,
        &["Dnscache"],
    );
    let postgres = demo(5120, "postgres.exe", ProcessSafetyClass::UserApp, &[]);
    let python = Demo {
        exe: Some(r"C:\Python312\python.exe".to_owned()),
        ..demo(7788, "python.exe", ProcessSafetyClass::DeveloperTool, &[])
    };
    let jupyter = demo(
        7790,
        "jupyter-lab.exe",
        ProcessSafetyClass::DeveloperTool,
        &[],
    );
    let any = demo(3300, "AnyDesk.exe", ProcessSafetyClass::UserApp, &[]);
    let spotify = demo(6310, "Spotify.exe", ProcessSafetyClass::UserApp, &[]);
    let ollama = demo(9012, "ollama.exe", ProcessSafetyClass::UserApp, &[]);
    use NetProto::{Tcp, Udp};
    let inputs = vec![
        socket(&node, Tcp, "0.0.0.0", 5173, 12, false),
        socket(&node, Tcp, "127.0.0.1", 9229, 12, false),
        socket(&system, Tcp, "0.0.0.0", 445, 600, true),
        socket(&system, Tcp, "::", 445, 600, true),
        socket(&rpc, Tcp, "0.0.0.0", 135, 600, true),
        socket(&rpc, Tcp, "::", 135, 600, true),
        socket(&rdp, Tcp, "0.0.0.0", 3389, 600, true),
        socket(&dns, Udp, "0.0.0.0", 5353, 600, true),
        socket(&postgres, Tcp, "127.0.0.1", 5432, 240, false),
        socket(&postgres, Tcp, "::1", 5432, 240, false),
        socket(&python, Tcp, "192.168.1.20", 8000, 35, false),
        socket(&jupyter, Tcp, "0.0.0.0", 8888, 90, false),
        socket(&any, Tcp, "0.0.0.0", 7070, 480, false),
        socket(&spotify, Tcp, "0.0.0.0", 57621, 300, false),
        socket(&ollama, Tcp, "127.0.0.1", 11434, 600, true),
    ];
    Fake {
        inputs,
        firewall: Arc::new(Firewall::Windows(WinPolicy::from_rules(RULES))),
    }
}
