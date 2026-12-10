//! Nodes, links and colors from the folded second-stage maps.

use std::collections::{BTreeMap, HashMap};

use super::sankey_model::{Acc, ColorKey, Key, Link, Model, Node};
use crate::theme;

pub(super) fn is_other(label: &str) -> bool {
    label.starts_with("Other (")
}

pub(super) fn assemble(
    stage1: &BTreeMap<Key, Acc>,
    stage2: &BTreeMap<Key, Acc>,
    by_service: bool,
    members: &[Vec<String>; 3],
) -> Model {
    let mut model = Model {
        by_service,
        ..Model::default()
    };
    let mut index: HashMap<(usize, String), usize> = HashMap::new();
    let mut node_at = |model: &mut Model, col: usize, label: &str, acc: &Acc| -> usize {
        *index.entry((col, label.to_owned())).or_insert_with(|| {
            let other = is_other(label);
            model.nodes.push(Node {
                col,
                label: label.to_owned(),
                value: 0.0,
                count: 0,
                bytes: 0,
                other,
                process: acc
                    .process
                    .filter(|_| col == 0 && !other)
                    .map(|(key, _)| key),
                procs: acc
                    .process
                    .filter(|_| col == 0)
                    .map_or(1, |(_, procs)| procs),
                members: if other {
                    members[col].clone()
                } else {
                    Vec::new()
                },
                source: acc.source.filter(|_| col == 2 && !other),
                color: ColorKey::Neutral,
            });
            model.nodes.len() - 1
        })
    };
    for ((app, service, _), acc) in stage1 {
        let (from, to) = (
            node_at(&mut model, 0, app, acc),
            node_at(&mut model, 1, service, acc),
        );
        model.links.push(link(from, to, from, acc));
    }
    let first_app = model
        .nodes
        .iter()
        .position(|node| node.col == 0)
        .unwrap_or(0);
    for ((service, dest, owner), acc) in stage2 {
        let from = node_at(&mut model, 1, service, acc);
        let to = node_at(&mut model, 2, dest, acc);
        let app = if by_service {
            first_app
        } else {
            node_at(&mut model, 0, owner, acc)
        };
        model.links.push(link(from, to, app, acc));
    }
    finish(&mut model);
    model
}

fn link(from: usize, to: usize, app: usize, acc: &Acc) -> Link {
    Link {
        from,
        to,
        value: acc.value,
        count: acc.count,
        bytes: acc.bytes,
        color: ColorKey::Neutral,
        app,
    }
}

/// Node weights from the links, totals, and colors.
fn finish(model: &mut Model) {
    for at in 0..model.links.len() {
        let (from, to) = (model.links[at].from, model.links[at].to);
        let (value, count, bytes) = (
            model.links[at].value,
            model.links[at].count,
            model.links[at].bytes,
        );
        // Stage 1 feeds columns 0 and 1, stage 2 feeds column 2.
        let targets = if model.nodes[from].col == 0 {
            [Some(from), Some(to)]
        } else {
            [None, Some(to)]
        };
        for node in targets.into_iter().flatten() {
            model.nodes[node].value += value;
            model.nodes[node].count += count;
            model.nodes[node].bytes += bytes;
        }
    }
    let apps = model.nodes.iter().filter(|node| node.col == 0);
    model.total = apps.clone().map(|node| node.value).sum();
    model.total_count = apps.clone().map(|node| node.count).sum();
    model.total_bytes = apps.map(|node| node.bytes).sum();
    colorize(model);
}

/// Rank colors: apps by weight (services when one app), `Other` gray.
fn colorize(model: &mut Model) {
    let col = usize::from(model.by_service);
    let mut ranked: Vec<usize> = (0..model.nodes.len())
        .filter(|&i| model.nodes[i].col == col)
        .collect();
    ranked.sort_by(|&a, &b| {
        let (x, y) = (&model.nodes[a], &model.nodes[b]);
        x.other
            .cmp(&y.other)
            .then_with(|| y.value.total_cmp(&x.value))
            .then_with(|| x.label.cmp(&y.label))
    });
    for (rank, &at) in ranked.iter().enumerate() {
        model.nodes[at].color = if model.nodes[at].other {
            ColorKey::Rest
        } else {
            ColorKey::Index(rank % theme::BANDS)
        };
    }
    for at in 0..model.links.len() {
        let link = &model.links[at];
        let stage1 = model.nodes[link.from].col == 0;
        let source = match (model.by_service, stage1) {
            (false, _) => link.app,
            (true, true) => link.to,
            (true, false) => link.from,
        };
        model.links[at].color = model.nodes[source].color;
    }
}
