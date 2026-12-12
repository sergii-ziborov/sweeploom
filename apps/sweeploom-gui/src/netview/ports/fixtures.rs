//! A believable set of listeners and firewall rules for the shot tour and the
//! tests. Nothing here touches a real process or the real firewall.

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
    services: &'static [&'static str],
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
        exe: None,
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
    "v2.31|Action=Allow|Active=TRUE|Dir=In|Protocol=6|LPort=445|RA4=LocalSubnet|RA6=LocalSubnet|Name=File and Printer Sharing (SMB-In)|",
    "v2.31|Action=Allow|Active=TRUE|Dir=In|Protocol=17|LPort=5353|RA4=LocalSubnet|Name=mDNS (UDP-In)|",
    "v2.31|Action=Allow|Active=TRUE|Dir=In|Protocol=6|LPort=8000|Name=Python (TCP-In)|",
    "v2.31|Action=Allow|Active=TRUE|Dir=In|Protocol=6|LPort=7070|Name=AnyDesk|",
    "v2.31|Action=Block|Active=TRUE|Dir=In|Protocol=6|LPort=8888|Name=Block Jupyter inbound|",
];

/// A development machine with a mix of local, LAN and open ports.
pub(crate) fn fake() -> Fake {
    let node = Demo {
        pid: 4242,
        name: "node.exe",
        class: ProcessSafetyClass::DevServer,
        services: &[],
    };
    let system = Demo {
        pid: 4,
        name: "System",
        class: ProcessSafetyClass::SystemCritical,
        services: &[],
    };
    let rpc = Demo {
        pid: 1180,
        name: "svchost.exe",
        class: ProcessSafetyClass::SystemService,
        services: &["RpcSs"],
    };
    let rdp = Demo {
        pid: 1760,
        name: "svchost.exe",
        class: ProcessSafetyClass::SystemService,
        services: &["TermService", "UmRdpService"],
    };
    let dns = Demo {
        pid: 1420,
        name: "svchost.exe",
        class: ProcessSafetyClass::SystemService,
        services: &["Dnscache"],
    };
    let postgres = Demo {
        pid: 5120,
        name: "postgres.exe",
        class: ProcessSafetyClass::UserApp,
        services: &[],
    };
    let python = Demo {
        pid: 7788,
        name: "python.exe",
        class: ProcessSafetyClass::DeveloperTool,
        services: &[],
    };
    let jupyter = Demo {
        pid: 7790,
        name: "jupyter-lab.exe",
        class: ProcessSafetyClass::DeveloperTool,
        services: &[],
    };
    let any = Demo {
        pid: 3300,
        name: "AnyDesk.exe",
        class: ProcessSafetyClass::UserApp,
        services: &[],
    };
    let spotify = Demo {
        pid: 6310,
        name: "Spotify.exe",
        class: ProcessSafetyClass::UserApp,
        services: &[],
    };
    let ollama = Demo {
        pid: 9012,
        name: "ollama.exe",
        class: ProcessSafetyClass::UserApp,
        services: &[],
    };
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
