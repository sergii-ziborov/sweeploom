//! Sankey model: paths folded into three columns of nodes (app, service,
//! destination) with the links between them.

use std::collections::{BTreeMap, BTreeSet, HashMap, HashSet};

use sweeploom_core::ProcessKey;
use sweeploom_network::NameSource;

use super::sankey_assemble::assemble;
use super::sankey_paths::SankeyPath;

/// Most second-stage bands kept; the smallest fold into the destination `Other`.
pub(crate) const MAX_BANDS: usize = 400;
/// Most names an `Other` node lists.
const MAX_MEMBERS: usize = 200;
/// Stand-in label of the destination `Other` until its member count is known.
const OTHER_DEST: &str = "Other (0)";

/// Color slot of a node or band; resolved against the theme at paint time.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(crate) enum ColorKey {
    /// A band color slot (see `theme::band`).
    Index(usize),
    /// The gray of folded `Other` nodes.
    Rest,
    /// No identity: destination bars.
    Neutral,
}

/// One node.
#[derive(Clone, Debug)]
pub(crate) struct Node {
    /// 0 app, 1 service, 2 destination.
    pub col: usize,
    /// Label.
    pub label: String,
    /// Weight.
    pub value: f64,
    /// Connections.
    pub count: u32,
    /// Bytes.
    pub bytes: u64,
    /// Folded `Other (k)` node.
    pub other: bool,
    /// A process of the app, for clicks.
    pub process: Option<ProcessKey>,
    /// Processes folded into the app.
    pub procs: u32,
    /// Names folded into an `Other` node, sorted; empty for named nodes.
    pub members: Vec<String>,
    /// Name source of a destination.
    pub source: Option<NameSource>,
    /// Bar color.
    pub color: ColorKey,
}

/// One band between neighbouring columns.
#[derive(Clone, Debug)]
pub(crate) struct Link {
    /// Source node.
    pub from: usize,
    /// Target node.
    pub to: usize,
    /// Weight.
    pub value: f64,
    /// Connections.
    pub count: u32,
    /// Bytes.
    pub bytes: u64,
    /// Band color.
    pub color: ColorKey,
    /// The app node the band belongs to.
    pub app: usize,
}

/// Nodes and links of one map.
#[derive(Clone, Debug, Default)]
pub(crate) struct Model {
    /// Nodes of all columns.
    pub nodes: Vec<Node>,
    /// Links of both stages.
    pub links: Vec<Link>,
    /// Total weight.
    pub total: f64,
    /// Total connections.
    pub total_count: u32,
    /// Total bytes.
    pub total_bytes: u64,
    /// One app in scope: bands take the color of their service.
    pub by_service: bool,
}

/// Top-N per column from the plot height: apps `H/26` (3 to 6), services `H/26`
/// (3 to 8), destinations `H/22` (4 to 12).
#[must_use]
pub(crate) fn limits(height: f32) -> [usize; 3] {
    let n = |divisor: f32, low: usize, high: usize| ((height / divisor) as usize).clamp(low, high);
    [n(26.0, 3, 6), n(26.0, 3, 8), n(22.0, 4, 12)]
}

/// Keep the `n - 1` heaviest names when more than `n` exist.
fn keep(totals: &HashMap<String, f64>, n: usize) -> HashSet<String> {
    if totals.len() <= n {
        return totals.keys().cloned().collect();
    }
    let mut ranked: Vec<(&String, f64)> =
        totals.iter().map(|(name, value)| (name, *value)).collect();
    ranked.sort_by(|a, b| b.1.total_cmp(&a.1).then_with(|| a.0.cmp(b.0)));
    ranked
        .into_iter()
        .take(n - 1)
        .map(|(name, _)| name.clone())
        .collect()
}

/// Build the model for a plot `height` points tall.
#[must_use]
pub(crate) fn build(paths: &[SankeyPath], height: f32) -> Model {
    build_capped(paths, height, MAX_BANDS)
}

pub(super) type Key = (String, String, String);

/// Weights folded into one link.
#[derive(Clone, Default)]
pub(super) struct Acc {
    pub(super) value: f64,
    pub(super) count: u32,
    pub(super) bytes: u64,
    pub(super) process: Option<(ProcessKey, u32)>,
    pub(super) source: Option<NameSource>,
}

impl Acc {
    pub(super) fn add(&mut self, path: &SankeyPath) {
        self.value += path.value;
        self.count += path.count;
        self.bytes += path.bytes;
        self.process = self.process.or(Some((path.process.0, path.procs)));
        self.source = self.source.or(path.source);
    }

    fn merge(&mut self, other: &Acc) {
        self.value += other.value;
        self.count += other.count;
        self.bytes += other.bytes;
        self.process = self.process.or(other.process);
    }
}

pub(crate) fn build_capped(paths: &[SankeyPath], height: f32, cap: usize) -> Model {
    if paths.is_empty() {
        return Model::default();
    }
    let [n_app, n_svc, n_dest] = limits(height);
    let sum_by = |pick: fn(&SankeyPath) -> &str| {
        let mut totals: HashMap<String, f64> = HashMap::new();
        for path in paths {
            *totals.entry(pick(path).to_owned()).or_default() += path.value;
        }
        totals
    };
    let (apps, services, dests) = (
        sum_by(|p| &p.process.1),
        sum_by(|p| &p.service),
        sum_by(|p| &p.dest),
    );
    let kept = [
        keep(&apps, n_app),
        keep(&services, n_svc),
        keep(&dests, n_dest),
    ];
    let fold = |set: &HashSet<String>, name: &str, total: usize| -> String {
        if set.contains(name) {
            name.to_owned()
        } else {
            format!("Other ({})", total - set.len())
        }
    };
    let by_service = apps.len() < 2;
    let mut stage1: BTreeMap<Key, Acc> = BTreeMap::new();
    let mut stage2: BTreeMap<Key, Acc> = BTreeMap::new();
    for path in paths {
        let app = fold(&kept[0], &path.process.1, apps.len());
        let service = fold(&kept[1], &path.service, services.len());
        let dest = if kept[2].contains(&path.dest) {
            path.dest.clone()
        } else {
            OTHER_DEST.to_owned()
        };
        let owner = if by_service {
            String::new()
        } else {
            app.clone()
        };
        stage1
            .entry((app, service.clone(), String::new()))
            .or_default()
            .add(path);
        stage2.entry((service, dest, owner)).or_default().add(path);
    }
    // The destination `Other` lists the names left out of the top N and the
    // ones whose bands the cap folded, so its count is that union.
    let mut folded = cap_stage2(&mut stage2, cap);
    folded.extend(unkept(&dests, &kept[2]));
    relabel_other(&mut stage2, folded.len());
    let members = [
        unkept(&apps, &kept[0]).into_iter().collect(),
        unkept(&services, &kept[1]).into_iter().collect(),
        folded.into_iter().take(MAX_MEMBERS).collect(),
    ];
    assemble(&stage1, &stage2, by_service, &members)
}

/// Names of `totals` that `kept` left out, sorted.
fn unkept(totals: &HashMap<String, f64>, kept: &HashSet<String>) -> BTreeSet<String> {
    totals
        .keys()
        .filter(|name| !kept.contains(*name))
        .cloned()
        .collect()
}

/// More than `cap` second-stage bands: the smallest fold into the `Other`
/// destination of their service and app. Returns the destinations they hid.
fn cap_stage2(stage2: &mut BTreeMap<Key, Acc>, cap: usize) -> BTreeSet<String> {
    let mut hidden = BTreeSet::new();
    while stage2.len() > cap {
        let smallest = stage2
            .iter()
            .filter(|(key, _)| key.1 != OTHER_DEST)
            .min_by(|a, b| a.1.value.total_cmp(&b.1.value).then_with(|| a.0.cmp(b.0)))
            .map(|(key, _)| key.clone());
        let Some(acc) = smallest.as_ref().and_then(|key| stage2.remove(key)) else {
            break;
        };
        let (service, dest, owner) = smallest.unwrap_or_default();
        hidden.insert(dest);
        stage2
            .entry((service, OTHER_DEST.to_owned(), owner))
            .or_default()
            .merge(&acc);
    }
    hidden
}

/// Give the destination `Other` bands their final `Other (n)` label.
fn relabel_other(stage2: &mut BTreeMap<Key, Acc>, count: usize) {
    let label = format!("Other ({count})");
    let keys: Vec<Key> = stage2
        .keys()
        .filter(|key| key.1 == OTHER_DEST)
        .cloned()
        .collect();
    for key in keys {
        if let Some(acc) = stage2.remove(&key) {
            let (service, _, owner) = key;
            stage2
                .entry((service, label.clone(), owner))
                .or_default()
                .merge(&acc);
        }
    }
}
