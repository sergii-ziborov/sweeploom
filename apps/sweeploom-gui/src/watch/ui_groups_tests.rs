//! Agent activity grouping (Show / Group / Quiet) and known-app polls.

use std::collections::HashSet;
use std::path::Path;

use super::*;
use crate::watch::origin::{Link, Origin, Trust};
use crate::watch::types::AlertState;

fn origin(pid: u32) -> Origin {
    let link = |name: &str, pid: u32, trust: Trust| Link {
        name: name.to_owned(),
        pid,
        exe: None,
        alive: true,
        trust,
        publisher: None,
        tool: None,
    };
    Origin {
        tool: "Claude Code".to_owned(),
        pid,
        started_ms: 1000 + u64::from(pid),
        cwd: Some(r"C:\Users\demo\Documents\GitHub\MyProjects".into()),
        chain: vec![
            link("powershell.exe", pid + 2, Trust::System),
            link("claude.exe", pid, Trust::Signed),
        ],
        trusted: true,
        built: false,
    }
}

/// High, Medium and Low fixture alerts, three Info alerts of two sessions,
/// two signed-app polls and one dismissed Info alert.
fn alerts() -> Vec<Alert> {
    let mut all = crate::watch::demo::alerts(&[], &[]);
    all.retain(|alert| !alert.state.is_dismissed());
    let template = all[0].clone();
    let agent = |pid: u32, title: &str| {
        let mut alert = template.clone();
        alert.severity = Severity::Info;
        alert.origin = Some(origin(pid));
        alert.title = title.to_owned();
        alert.count = 3;
        alert
    };
    all.push(agent(10, "a"));
    all.push(agent(10, "b"));
    all.push(agent(40, "c"));
    let mut gone = agent(10, "d");
    gone.state = AlertState::Dismissed {
        severity: Severity::Info,
        at: gone.last_seen,
    };
    all.push(gone);
    for name in ["GitHubDesktop.exe", "OneDrive.exe"] {
        let mut poll = template.clone();
        poll.severity = Severity::Low;
        poll.poll = true;
        poll.actor.name = name.to_owned();
        all.push(poll);
    }
    all
}

fn list(alerts: &[Alert], mode: AgentMode, open: &HashSet<String>) -> Vec<Item> {
    let order: Vec<usize> = (0..alerts.len()).collect();
    let (order, hidden) = quiet(alerts, order, mode);
    let opts = ListOpts {
        mode,
        open,
        hidden,
        home: Path::new(r"C:\Users\demo"),
    };
    items(alerts, &order, &opts)
}

fn groups(items: &[Item]) -> Vec<&Group> {
    (items.iter())
        .filter_map(|item| match item {
            Item::Group(group) => Some(group),
            _ => None,
        })
        .collect()
}

fn heads(items: &[Item]) -> Vec<&str> {
    (items.iter())
        .filter_map(|item| match item {
            Item::Head(text, _) => Some(text.as_str()),
            _ => None,
        })
        .collect()
}

#[test]
fn group_folds_each_session_into_one_closed_row() {
    let all = alerts();
    let items = list(&all, AgentMode::Group, &HashSet::new());
    assert!(
        heads(&items).contains(&"AGENT ACTIVITY \u{b7} 3"),
        "{:?}",
        heads(&items)
    );
    let groups = groups(&items);
    let agents: Vec<&&Group> = groups.iter().filter(|g| g.key != POLL).collect();
    assert_eq!(agents.len(), 2, "one row per session");
    assert_eq!(agents[0].members.len(), 2);
    assert!(
        agents[0]
            .title
            .contains("Started by Claude Code (PID 10, ~"),
        "{}",
        agents[0].title
    );
    assert!(
        agents[0].sub.starts_with("2 alerts, 6 events"),
        "{}",
        agents[0].sub
    );
    assert!(
        !items.iter().any(|item| matches!(item, Item::Child(_))),
        "closed"
    );
    // No Info alert is a plain row; the dismissed one is under DISMISSED.
    let rows: Vec<usize> = (items.iter())
        .filter_map(|item| match item {
            Item::Row(at) => Some(*at),
            _ => None,
        })
        .collect();
    let info_rows: Vec<&Alert> = rows
        .iter()
        .map(|at| &all[*at])
        .filter(|a| is_agent(a))
        .collect();
    assert_eq!(info_rows.len(), 1);
    assert!(info_rows[0].state.is_dismissed());
}

#[test]
fn an_open_group_lists_its_alerts_under_it() {
    let all = alerts();
    let key = group_key(&all[all.len() - 6], AgentMode::Group).expect("agent alert");
    let open: HashSet<String> = [key.clone()].into();
    let items = list(&all, AgentMode::Group, &open);
    let at = (items.iter())
        .position(|item| matches!(item, Item::Group(g) if g.key == key))
        .expect("group row");
    assert!(matches!(items[at + 1], Item::Child(_)));
    assert!(matches!(items[at + 2], Item::Child(_)));
    assert!(!matches!(items[at + 3], Item::Child(_)));
    let shown: Vec<usize> = items.iter().filter_map(Item::alert).collect();
    assert!(
        shown.contains(&(all.len() - 6)),
        "keyboard order reaches open children"
    );
}

#[test]
fn show_lists_info_alerts_one_by_one() {
    let all = alerts();
    let items = list(&all, AgentMode::Show, &HashSet::new());
    assert!(heads(&items).contains(&"INFO \u{b7} 3"));
    assert!(groups(&items).iter().all(|g| g.key == POLL));
}

#[test]
fn quiet_leaves_agent_activity_out_and_says_how_much() {
    let all = alerts();
    let order: Vec<usize> = (0..all.len()).collect();
    let (shown, hidden) = quiet(&all, order, AgentMode::Quiet);
    assert_eq!(hidden, 4, "the dismissed one too");
    assert!(shown.iter().all(|at| !is_agent(&all[*at])));
    let items = list(&all, AgentMode::Quiet, &HashSet::new());
    assert!(
        heads(&items).iter().any(|h| h.contains("4 hidden")),
        "{:?}",
        heads(&items)
    );
}

#[test]
fn signed_app_polls_are_one_low_row_with_their_explanation() {
    let all = alerts();
    let items = list(&all, AgentMode::Group, &HashSet::new());
    let poll = (groups(&items).into_iter())
        .find(|g| g.key == POLL)
        .expect("poll group");
    assert_eq!(poll.title, "Known app update/poll");
    assert_eq!(poll.members.len(), 2);
    assert!(
        poll.sub.contains("GitHubDesktop.exe, OneDrive.exe"),
        "{}",
        poll.sub
    );
    let low = (items.iter())
        .position(|item| matches!(item, Item::Head(h, _) if h.starts_with("LOW")))
        .expect("low heading");
    let at = (items.iter())
        .position(|item| matches!(item, Item::Group(g) if g.key == POLL))
        .expect("poll row");
    assert!(at > low, "the poll row sits under Low");
}
