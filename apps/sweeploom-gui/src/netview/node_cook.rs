//! The facts and Watch alerts of the open node, computed once per sample.

use std::collections::HashSet;
use std::sync::Arc;

use eframe::egui;

use super::ctx::NetCtx;
use super::node::{Cooked, NodeOpen, NodeRef};
use super::node_facts;
use crate::watch::{AlertBrief, Query};
/// Watch alerts about a node: an Other node takes the union over its members.
fn alerts_of(ctx: &NetCtx<'_>, node: &NodeRef) -> Vec<AlertBrief> {
    let Some(watch) = ctx.alerts() else {
        return Vec::new();
    };
    let mut all = match node {
        NodeRef::App { name, .. } => watch.alerts_for(Query::App(name)),
        NodeRef::Service { label } => watch.alerts_for(Query::Service(label)),
        NodeRef::Dest { group } => watch.alerts_for(Query::Dest(group)),
        NodeRef::Link {
            app, service, dest, ..
        } => watch.link_alerts(app, service, dest.as_deref()),
        NodeRef::Other { col, members, .. } => members
            .iter()
            .flat_map(|name| {
                watch.alerts_for(match col {
                    0 => Query::App(name),
                    1 => Query::Service(name),
                    _ => Query::Dest(name),
                })
            })
            .collect(),
    };
    let mut seen = HashSet::new();
    all.retain(|brief| seen.insert(brief.id));
    all.sort_by(|a, b| (b.severity.cmp(&a.severity)).then_with(|| b.last_seen.cmp(&a.last_seen)));
    all.truncate(8);
    all
}

#[derive(Clone)]
struct Cached {
    key: (u32, u64, bool),
    cooked: Arc<Cooked>,
}

/// The facts of `open`, recomputed once per sample; a paused view keeps them.
pub(super) fn cooked(
    egui_ctx: &egui::Context,
    net: &NetCtx<'_>,
    open: &NodeOpen,
    paused: bool,
) -> Arc<Cooked> {
    let paused = net.local_pause(paused);
    let slot = egui::Id::new(("sweeploom-node-facts", open.serial));
    let key = (net.history.epoch, net.scope_hash, open.loopback);
    let hit = egui_ctx.data(|data| data.get_temp::<Cached>(slot));
    if let Some(hit) = hit.filter(|hit| hit.key == key || paused) {
        return hit.cooked;
    }
    let cooked = Arc::new(Cooked {
        facts: node_facts::facts(net, &open.node, open.loopback),
        alerts: alerts_of(net, &open.node),
    });
    egui_ctx.data_mut(|data| {
        data.insert_temp(
            slot,
            Cached {
                key,
                cooked: Arc::clone(&cooked),
            },
        );
    });
    cooked
}
