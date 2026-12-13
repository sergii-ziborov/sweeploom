//! Debug builds only: the node a shot opens, picked from the fake history.

#[cfg(debug_assertions)]
use super::node::NodeRef;
#[cfg(debug_assertions)]
use sweeploom_core::ProcessKey;

/// Which node of the fake history a shot opens.
#[cfg(debug_assertions)]
#[derive(Clone, Copy, Debug)]
pub(crate) enum Showcase {
    /// The app with the most flows.
    App,
    /// "HTTPS".
    Service,
    /// The destination with the most flows.
    Dest,
    /// A hand-made `Other` of the four smallest destinations.
    Other,
    /// The busiest app's HTTPS link to its most visited destination.
    Link,
}

#[cfg(debug_assertions)]
impl super::NetScreen {
    /// The node a shot opens, picked from the history so it is never empty.
    pub(crate) fn showcase_node(&self, which: Showcase) -> Option<NodeRef> {
        use std::collections::HashMap;
        let mut apps: HashMap<&str, (usize, ProcessKey)> = HashMap::new();
        let mut dests: HashMap<String, usize> = HashMap::new();
        for record in self.flows.iter().filter(|r| r.key.remote.is_some()) {
            if super::flow_rows::is_loopback_flow(record) {
                continue;
            }
            let entry = apps
                .entry(record.process.as_str())
                .or_insert((0, record.key.owner));
            entry.0 += 1;
            let host = record.host.clone();
            *dests.entry(super::domain::group(&host)).or_default() += 1;
        }
        let mut ranked: Vec<(String, usize)> = dests.into_iter().collect();
        ranked.sort_by(|a, b| b.1.cmp(&a.1).then_with(|| a.0.cmp(&b.0)));
        match which {
            Showcase::App => apps
                .into_iter()
                .max_by_key(|(name, (count, _))| (*count, std::cmp::Reverse(*name)))
                .map(|(name, (_, rep))| NodeRef::App {
                    name: name.to_owned(),
                    rep,
                }),
            Showcase::Service => Some(NodeRef::Service {
                label: "HTTPS".to_owned(),
            }),
            Showcase::Dest => ranked.first().map(|(group, _)| NodeRef::Dest {
                group: group.clone(),
            }),
            Showcase::Link => {
                let (name, (_, rep)) = apps
                    .iter()
                    .max_by_key(|(name, (count, _))| (*count, std::cmp::Reverse(**name)))?;
                let mut to: HashMap<String, usize> = HashMap::new();
                for record in self.flows.iter().filter(|r| r.process == *name) {
                    let at = super::node_match::place(record);
                    if at.label == "HTTPS" && !super::flow_rows::is_loopback_flow(record) {
                        *to.entry(at.dest.unwrap_or_default()).or_default() += 1;
                    }
                }
                let (dest, _) = to
                    .into_iter()
                    .max_by(|a, b| a.1.cmp(&b.1).then_with(|| b.0.cmp(&a.0)))?;
                Some(NodeRef::Link {
                    app: (*name).to_owned(),
                    rep: Some(*rep),
                    single: true,
                    service: "HTTPS".to_owned(),
                    dest: Some(dest),
                })
            }
            Showcase::Other => {
                let mut members: Vec<String> = ranked
                    .iter()
                    .rev()
                    .take(4)
                    .map(|(g, _)| g.clone())
                    .collect();
                members.sort();
                Some(NodeRef::Other {
                    col: 2,
                    label: format!("Other ({})", members.len()),
                    members,
                    also: Vec::new(),
                })
            }
        }
    }
}
