//! What a click on the Sankey map asks for: a node modal, the Inspector or a filter.

use sweeploom_core::ProcessKey;

use super::flow_filter::term;
use super::node::NodeRef;
use super::sankey_model::Model;
use super::sankey_paint::{Hit, Scene};
/// What a click on the map asks for.
#[derive(Clone, Debug, PartialEq)]
pub(crate) enum Click {
    /// Single click on a bar or its visible label: open the node modal.
    Node(NodeRef),
    /// Ctrl/Cmd+click on an App bar or label: open the Inspector directly.
    InspectApp(ProcessKey),
    /// Ctrl/Cmd+click on a band: straight to Flows, filtered. A plain click on
    /// a band is `Node(NodeRef::Link)`. `dest` is `None` for stage-1
    /// (App -> Service) bands. `app` is set only when the app is one process,
    /// so a pid can name it.
    Band {
        /// The app's process, when it is the only one.
        app: Option<ProcessKey>,
        /// The app's name.
        app_name: String,
        /// The service the band passes through.
        service: String,
        /// The destination of a stage-2 band.
        dest: Option<String>,
    },
}

impl Click {
    /// The filter box text a band click sets: `pid:12 HTTPS` or
    /// `"Google Chrome" HTTPS` for stage 1, the destination for stage 2.
    #[must_use]
    pub(crate) fn filter(&self) -> Option<String> {
        let Self::Band {
            app,
            app_name,
            service,
            dest,
        } = self
        else {
            return None;
        };
        Some(match (dest, app) {
            (Some(dest), _) => term(dest),
            (None, Some(key)) => format!("pid:{} {}", key.pid, term(service)),
            (None, None) => format!("{} {}", term(app_name), term(service)),
        })
    }
}

/// The node of the model as the modal names it.
fn node_ref(model: &Model, at: usize) -> Option<NodeRef> {
    let node = &model.nodes[at];
    if node.other {
        let also = model
            .nodes
            .iter()
            .filter(|named| named.col == 2 && !named.other)
            .map(|named| &named.label)
            .filter(|label| node.col == 2 && node.members.contains(label))
            .cloned()
            .collect();
        return Some(NodeRef::Other {
            col: node.col as u8,
            label: node.label.clone(),
            members: node.members.clone(),
            also,
        });
    }
    Some(match node.col {
        0 => NodeRef::App {
            name: node.label.clone(),
            rep: node.process?,
        },
        1 => NodeRef::Service {
            label: node.label.clone(),
        },
        _ => NodeRef::Dest {
            group: node.label.clone(),
        },
    })
}

/// What clicking `hit` does. `ctrl` is Ctrl, or Cmd on macOS: on an App bar it
/// opens the Inspector, on a band it jumps to Flows.
#[must_use]
pub(crate) fn click_of(scene: &Scene, hit: Hit, ctrl: bool) -> Option<Click> {
    let model = &scene.model;
    match hit {
        Hit::Node(at) => {
            let node = &model.nodes[at];
            if let Some(key) = node
                .process
                .filter(|_| ctrl && node.col == 0 && !node.other)
            {
                return Some(Click::InspectApp(key));
            }
            node_ref(model, at).map(Click::Node)
        }
        Hit::Band(at) => {
            let link = &model.links[at];
            let (from, to) = (&model.nodes[link.from], &model.nodes[link.to]);
            let app = &model.nodes[link.app];
            // A band that touches a folded node opens that node instead: no
            // flow carries the name Other (k), so a link to it owns nothing.
            let stage_two = from.col == 1 && to.col == 2;
            let folded = if from.col == 0 && from.other {
                Some(link.from)
            } else if to.other {
                Some(link.to)
            } else if from.other {
                Some(link.from)
            } else if stage_two && app.other {
                Some(link.app)
            } else {
                None
            };
            if let Some(folded) = folded {
                return node_ref(model, folded).map(Click::Node);
            }
            let single = app.procs == 1 && !app.other;
            let service = if from.col == 0 {
                &to.label
            } else {
                &from.label
            }
            .clone();
            let dest = (from.col != 0).then(|| to.label.clone());
            if !ctrl {
                // A plain click opens the link modal, in the node modal's frame.
                return Some(Click::Node(NodeRef::Link {
                    app: app.label.clone(),
                    rep: app.process,
                    single,
                    service,
                    dest,
                }));
            }
            Some(Click::Band {
                app: app.process.filter(|_| single),
                app_name: app.label.clone(),
                service,
                dest,
            })
        }
    }
}
