//! Tests of the fixture alerts.

use super::*;

#[test]
fn the_fixture_matches_the_spec_table() {
    let all = alerts(&[], &[]);
    assert_eq!(all.len(), 8);
    let high = all.iter().filter(|a| a.severity == Severity::High).count();
    assert_eq!(high, 3);
    assert!(all.iter().any(|a| a.refired));
    assert!(all.iter().any(|a| a.state.is_dismissed()));
    let mut ids: Vec<_> = all.iter().map(|a| a.id).collect();
    ids.sort();
    ids.dedup();
    assert_eq!(ids.len(), 8);
    assert!(
        all.iter()
            .all(|a| a.card.is_some() && !a.rule.why.is_empty())
    );
}

#[test]
fn the_beacon_follows_the_net_owner_and_destination() {
    let owner = (ProcessKey::new(77, None), "sweeploom-gui.exe".to_owned());
    let all = alerts(
        std::slice::from_ref(&owner),
        &["cdn.example.net".to_owned()],
    );
    let beacon = all.iter().find(|a| a.rule.id == "net.beacon").unwrap();
    assert_eq!(beacon.actor.name, "sweeploom-gui.exe");
    assert_eq!(beacon.dest.as_deref(), Some("cdn.example.net"));
    assert_eq!(beacon.procs, vec![owner.0]);
    assert!(beacon.title.contains("cdn.example.net"));
}
