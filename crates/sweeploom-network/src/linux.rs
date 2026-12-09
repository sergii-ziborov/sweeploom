//! `/proc` TCP/UDP inode → PID map. Byte rates stay unavailable without eBPF.

use std::collections::HashMap;
use std::fs;

use sweeploom_core::NetProto;

use super::linux_parse::{parse_table, socket_inode};
use super::{Endpoint, PidTable};

const TABLES: [(&str, NetProto); 4] = [
    ("/proc/net/tcp", NetProto::Tcp),
    ("/proc/net/tcp6", NetProto::Tcp),
    ("/proc/net/udp", NetProto::Udp),
    ("/proc/net/udp6", NetProto::Udp),
];

/// Load TCP/UDP endpoints keyed by owning PID.
#[must_use]
pub(crate) fn load() -> PidTable {
    let mut by_inode: HashMap<u64, Endpoint> = HashMap::new();
    for (path, proto) in TABLES {
        if let Ok(text) = fs::read_to_string(path) {
            by_inode.extend(parse_table(&text, proto));
        }
    }
    let mut table = PidTable::default();
    let Ok(proc) = fs::read_dir("/proc") else {
        return table;
    };
    for entry in proc.flatten() {
        let Some(pid) = entry
            .file_name()
            .to_str()
            .and_then(|name| name.parse::<u32>().ok())
        else {
            continue;
        };
        let Ok(fds) = fs::read_dir(entry.path().join("fd")) else {
            continue;
        };
        for fd in fds.flatten() {
            let Ok(target) = fs::read_link(fd.path()) else {
                continue;
            };
            let Some(inode) = target.to_str().and_then(socket_inode) else {
                continue;
            };
            if let Some(endpoint) = by_inode.get(&inode) {
                table.by_pid.entry(pid).or_default().push(endpoint.clone());
            }
        }
    }
    table
}
