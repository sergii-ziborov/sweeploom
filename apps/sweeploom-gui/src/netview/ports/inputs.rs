//! The live listeners, read from the flow history and the process sample.

use std::collections::{HashMap, HashSet};

use sweeploom_core::{ProcessKey, ProcessSafetyClass};

use super::row::Input;
use crate::netview::ctx::NetCtx;
use crate::netview::service_names;

/// Every open listening socket, with its owner. Runs when a sample arrives,
/// not every frame.
///
/// `running` is the set of processes that run now, when `ctx` shows a past
/// moment: only their pids still mean what they meant, so only they get the
/// Windows services they host looked up. A past row whose owner is gone shows
/// no services ("unknown at this moment"); a reused pid never borrows another
/// process's services.
pub(super) fn live(ctx: &NetCtx, running: Option<&HashSet<ProcessKey>>) -> Vec<Input> {
    let mut inbound: HashMap<(ProcessKey, u16), usize> = HashMap::new();
    for record in ctx
        .records()
        .filter(|r| r.inbound && !r.is_closed() && r.key.remote.is_some())
    {
        *inbound
            .entry((record.key.owner, record.key.local.port()))
            .or_default() += 1;
    }
    let owners = ctx.processes();
    ctx.records()
        .filter(|record| record.is_listener() && !record.is_closed())
        .map(|record| {
            let owner = owners.get(&record.key.owner);
            let port = record.key.local.port();
            let known = running.is_none_or(|keys| keys.contains(&record.key.owner));
            Input {
                owner: record.key.owner,
                pid: record.pid,
                process: record.process.clone(),
                exe: owner.and_then(|process| process.exe.clone()),
                class: owner.map_or(ProcessSafetyClass::Unknown, |p| p.safety_class),
                services: if known {
                    service_names::hosted(&record.process, record.pid)
                } else {
                    Vec::new()
                },
                proto: record.key.proto,
                addr: record.key.local.ip(),
                port,
                first_seen: record.first_seen,
                preexisting: record.preexisting,
                connections: inbound.get(&(record.key.owner, port)).copied().unwrap_or(0),
            }
        })
        .collect()
}
