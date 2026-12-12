//! More agent fixtures: anchors that are named but never calm an alert.

use std::time::{Duration, SystemTime};

use sweeploom_core::ProcessKey;

use super::{Alert, CMD, PROJECT, PS, Trust, alert, attributed, cmdline, link, origin};

/// A `claude.exe` signed by another publisher, and a dev server: both are
/// named in the alert, neither lowers it.
pub(super) fn untrusted_anchors(now: SystemTime) -> Vec<Alert> {
    let copied = r"C:\Users\demo\.local\bin\claude.exe";
    let key = ProcessKey::new(61010, Some(now - Duration::from_secs(1200)));
    let chain = vec![
        link("powershell.exe", 61030, PS, Trust::System, true),
        link("cmd.exe", 61021, CMD, Trust::System, true),
        link("claude.exe", 61010, copied, Trust::Foreign, true),
    ];
    let title = "powershell.exe ran a command line with policy bypass from cmd.exe";
    let foreign = alert(cmdline(title, "hidden window", 3, 2), now, 61030);
    let foreign = attributed(foreign, origin("Claude Code", key, PROJECT, chain, false));
    let node = r"C:\Users\demo\AppData\Local\Programs\nodejs\node.exe";
    let key = ProcessKey::new(62010, Some(now - Duration::from_secs(2400)));
    let chain = vec![
        link("powershell.exe", 62030, PS, Trust::System, true),
        link("node.exe", 62010, node, Trust::Signed, true),
    ];
    let title = "powershell.exe ran a command line with encoded command from node.exe";
    let mut spec = cmdline(title, "encoded", 5, 6);
    spec.parent = Some(("node.exe", node));
    spec.grand = None;
    let dev = alert(spec, now, 62030);
    let site = r"C:\Users\demo\Documents\GitHub\site";
    let dev = attributed(dev, origin("Dev server", key, site, chain, false));
    vec![foreign, dev]
}

#[cfg(test)]
mod tests {
    use super::super::*;
    use crate::watch::origin::Trust;
    use crate::watch::types::Severity;

    #[test]
    fn the_agent_fixture_has_groups_a_stranger_and_polls() {
        let all = alerts(None);
        let info = all.iter().filter(|a| a.severity == Severity::Info).count();
        assert_eq!(info, 4);
        let fake = all
            .iter()
            .find(|a| a.origin.as_ref().is_some_and(|o| !o.trusted));
        assert_eq!(fake.map(|a| a.severity), Some(Severity::Medium));
        assert_eq!(all.iter().filter(|a| a.poll).count(), 2);
        let decoded = all.iter().find_map(|a| a.card.as_ref()?.decoded.clone());
        assert!(decoded.is_some_and(|text| text.contains("mcp.mjs")));
        let mut ids: Vec<_> = all.iter().map(|a| a.id).collect();
        ids.sort();
        ids.dedup();
        assert_eq!(ids.len(), all.len());
    }

    #[test]
    fn a_foreign_signer_and_a_dev_server_are_named_but_stay_medium() {
        let all = alerts(None);
        let named = |f: &dyn Fn(&crate::watch::origin::Origin) -> bool| {
            all.iter()
                .find(|a| a.origin.as_ref().is_some_and(f))
                .map(|a| a.severity)
        };
        let foreign =
            |o: &crate::watch::origin::Origin| o.chain.iter().any(|l| l.trust == Trust::Foreign);
        assert_eq!(named(&foreign), Some(Severity::Medium));
        assert_eq!(named(&|o| o.helper()), Some(Severity::Medium));
    }
}
