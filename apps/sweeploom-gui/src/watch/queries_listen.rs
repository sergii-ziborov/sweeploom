//! The Ports screen's question to Watch: is there an alert about this listener?

use sweeploom_core::{NetProto, ProcessKey};

use super::types::AlertState;
use super::{AlertBrief, Watch};

impl Watch {
    /// The open `net.listen_any` alert for this process and port, the most
    /// severe and newest. The Ports screen links to it. The rule looks at TCP
    /// listeners only, so a UDP port never has one.
    pub(crate) fn listen_alert(
        &self,
        owner: ProcessKey,
        proto: NetProto,
        port: u16,
    ) -> Option<AlertBrief> {
        if proto != NetProto::Tcp {
            return None;
        }
        let target = format!("tcp/{port}");
        self.book
            .alerts
            .iter()
            .filter(|alert| {
                matches!(alert.state, AlertState::New | AlertState::Seen)
                    && alert.rule.id == "net.listen_any"
                    && alert.target == target
                    && alert.procs.contains(&owner)
            })
            .max_by_key(|alert| (alert.severity, alert.last_seen))
            .map(|alert| AlertBrief {
                id: alert.id,
                severity: alert.severity,
                title: alert.title.clone(),
                last_seen: alert.last_seen,
            })
    }
}
