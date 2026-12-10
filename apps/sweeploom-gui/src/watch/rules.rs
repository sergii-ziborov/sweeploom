//! Running the sample rules. Each rule is a pure function of one [`Ctx`]: no
//! file system, no network, no clock.

use std::collections::HashSet;
use std::net::SocketAddr;
use std::time::SystemTime;

use sweeploom_network::NameSource;

use super::SampleInfo;
use super::book::Book;
use super::connlog::{ConnectLog, LogKey};
use super::finding::Finding;
use super::memory::Memory;
use super::places::Places;
use super::procs::{Proc, Procs};
use crate::netview::{FlowHistory, FlowRecord};

/// Everything a sample rule may read.
pub(crate) struct Ctx<'a> {
    /// Sample time.
    pub now: SystemTime,
    /// Kind, cadence and byte counts.
    pub info: SampleInfo,
    /// Observed gap since the previous sample, seconds.
    pub gap: f32,
    /// Largest observed gap in the last 30 minutes, seconds.
    pub max_gap: f32,
    /// This sample's processes.
    pub procs: &'a Procs,
    /// Flow history, already holding this sample.
    pub flows: &'a FlowHistory,
    /// Known folders.
    pub places: &'a Places,
    /// What Watch remembers.
    pub mem: &'a Memory,
    /// Connection starts per key.
    pub log: &'a ConnectLog,
    /// Log keys that changed in this sample.
    pub changed: &'a [LogKey],
    /// Where a destination's name came from.
    pub names: fn(&SocketAddr) -> NameSource,
    /// Current alerts, for second signals.
    pub book: &'a Book,
    /// Rules turned off.
    pub off: &'a HashSet<&'static str>,
}

impl<'a> Ctx<'a> {
    /// The rule is on.
    pub(crate) fn on(&self, id: &str) -> bool {
        !self.off.contains(id)
    }

    /// Records present in this sample, with their live owner.
    pub(crate) fn live(&self) -> impl Iterator<Item = (&'a FlowRecord, &'a Proc)> + '_ {
        let now = self.flows.now();
        let procs = self.procs;
        self.flows
            .iter()
            .filter(move |record| !record.is_closed() && Some(record.last_seen) == now)
            .filter_map(move |record| procs.get(record.key.owner).map(|proc| (record, proc)))
    }

    /// Every record in the history whose owner is alive.
    pub(crate) fn owned(&self) -> impl Iterator<Item = (&'a FlowRecord, &'a Proc)> + '_ {
        let procs = self.procs;
        self.flows
            .iter()
            .filter_map(move |record| procs.get(record.key.owner).map(|proc| (record, proc)))
    }

    /// Seconds between `earlier` and the sample.
    pub(crate) fn age(&self, earlier: SystemTime) -> f32 {
        self.now
            .duration_since(earlier)
            .map_or(0.0, |gap| gap.as_secs_f32())
    }
}

/// The public remote of an outbound connection.
pub(crate) fn public_remote(record: &FlowRecord) -> Option<SocketAddr> {
    record
        .key
        .remote
        .filter(|remote| !record.inbound && super::finding::public(remote.ip()))
}

/// Run every sample rule. Findings of turned-off rules are dropped.
pub(crate) fn run(ctx: &Ctx) -> Vec<Finding> {
    let mut out = Vec::new();
    super::rules_net::lolbin(ctx, &mut out);
    super::rules_net::raw_ip(ctx, &mut out);
    super::rules_net::odd_port(ctx, &mut out);
    super::rules_net::listen_any(ctx, &mut out);
    super::rules_net::tunnel(ctx, &mut out);
    if ctx.on("net.beacon") {
        super::rules_rate::beacon(ctx, &mut out);
    }
    super::rules_rate::fanout(ctx, &mut out);
    super::rules_rate::upload(ctx, &mut out);
    super::rules_app::masquerade(ctx, &mut out);
    super::rules_app::child_shell(ctx, &mut out);
    super::rules_app::cmdline(ctx, &mut out);
    super::rules_app::hidden_hog(ctx, &mut out);
    super::rules_app::browser_debug(ctx, &mut out);
    super::rules_app::remote_access(ctx, &mut out);
    super::rules_app::exe_gone(ctx, &mut out);
    // Last: it looks for a second signal among the findings above.
    super::rules_app::temp_exe(ctx, &mut out);
    out.retain(|finding| ctx.on(finding.rule));
    out
}
