//! The lines of the alert list: severity headings, alert rows, and the
//! collapsible groups for a trusted agent session's own activity (one per
//! session) and for signed apps' update or sync polls.

use std::collections::HashSet;
use std::path::Path;

use super::types::{Alert, Severity};
use super::ui_parts::sev_label;
use crate::prefs::AgentMode;
use crate::theme::Tone;

/// Key of the known-app poll group.
pub(super) const POLL: &str = "poll";

/// A collapsible group of alerts.
#[derive(Clone, Debug, PartialEq)]
pub(super) struct Group {
    /// Stable key, kept in `UiState::open_groups`.
    pub key: String,
    /// "Agent activity: Started by Claude Code (PID 21496, ~/x)".
    pub title: String,
    /// One quiet line under the title.
    pub sub: String,
    /// Alerts in it, by position in the book.
    pub members: Vec<usize>,
    /// Its alerts are listed under it.
    pub open: bool,
}

/// One line of the list.
#[derive(Clone, Debug, PartialEq)]
pub(super) enum Item {
    /// A group title: "HIGH \u{b7} 2".
    Head(String, Tone),
    /// An alert, by position in the book.
    Row(usize),
    /// An alert listed under an open group.
    Child(usize),
    /// A collapsible group.
    Group(Group),
}

impl Item {
    /// The alert this line selects, if it is an alert.
    pub(super) fn alert(&self) -> Option<usize> {
        match self {
            Self::Row(at) | Self::Child(at) => Some(*at),
            Self::Head(..) | Self::Group(_) => None,
        }
    }
}

/// What the list layout depends on besides the alerts.
pub(super) struct ListOpts<'a> {
    /// Agent activity: Show, Group or Quiet.
    pub mode: AgentMode,
    /// Groups the user opened.
    pub open: &'a HashSet<String>,
    /// Agent alerts left out by Quiet.
    pub hidden: usize,
    /// Home folder, for `~/` paths.
    pub home: &'a Path,
}

/// A trusted agent session's own activity.
pub(super) fn is_agent(alert: &Alert) -> bool {
    alert.severity == Severity::Info
}

/// The group an open alert belongs to under `mode`, if any.
pub(super) fn group_key(alert: &Alert, mode: AgentMode) -> Option<String> {
    if alert.state.is_dismissed() {
        return None;
    }
    if alert.poll && alert.severity == Severity::Low {
        return Some(POLL.to_owned());
    }
    let origin = alert.origin.as_ref().filter(|_| is_agent(alert))?;
    (mode == AgentMode::Group).then(|| format!("agent:{}", origin.session_key()))
}

/// Quiet leaves agent activity out of the list: the shown order and how many
/// were left out.
pub(super) fn quiet(alerts: &[Alert], order: Vec<usize>, mode: AgentMode) -> (Vec<usize>, usize) {
    if mode != AgentMode::Quiet {
        return (order, 0);
    }
    let (hidden, shown): (Vec<usize>, Vec<usize>) =
        order.into_iter().partition(|at| is_agent(&alerts[*at]));
    (shown, hidden.len())
}

fn plural(n: usize, word: &str) -> String {
    format!("{n} {word}{}", if n == 1 { "" } else { "s" })
}

/// Group `picks` (in order) by their group key; others stay plain rows.
fn grouped(alerts: &[Alert], picks: &[usize], opts: &ListOpts, out: &mut Vec<Item>) {
    let mut groups: Vec<Group> = Vec::new();
    let mut lines: Vec<Result<usize, usize>> = Vec::new();
    for at in picks {
        let Some(key) = group_key(&alerts[*at], opts.mode) else {
            lines.push(Ok(*at));
            continue;
        };
        match groups.iter().position(|group| group.key == key) {
            Some(index) => groups[index].members.push(*at),
            None => {
                lines.push(Err(groups.len()));
                let open = opts.open.contains(&key);
                groups.push(Group {
                    key,
                    title: String::new(),
                    sub: String::new(),
                    members: vec![*at],
                    open,
                });
            }
        }
    }
    for line in lines {
        match line {
            Ok(at) => out.push(Item::Row(at)),
            Err(index) => {
                let mut group = groups[index].clone();
                describe(alerts, &mut group, opts.home);
                let members = group.members.clone();
                let open = group.open;
                out.push(Item::Group(group));
                if open {
                    out.extend(members.into_iter().map(Item::Child));
                }
            }
        }
    }
}

/// Title and subtitle of a group from its members.
fn describe(alerts: &[Alert], group: &mut Group, home: &Path) {
    let members: Vec<&Alert> = group.members.iter().map(|at| &alerts[*at]).collect();
    let events: u32 = members.iter().map(|alert| alert.count).sum();
    let counts = format!(
        "{}, {}",
        plural(members.len(), "alert"),
        plural(events as usize, "event")
    );
    if group.key == POLL {
        let mut names: Vec<&str> = members.iter().map(|a| a.actor.name.as_str()).collect();
        names.dedup();
        group.title = "Known app update/poll".to_owned();
        group.sub = format!(
            "{counts} \u{b7} signed apps checking in: {}",
            names.join(", ")
        );
        return;
    }
    let chip = (members.first())
        .and_then(|alert| alert.origin.as_ref())
        .map_or_else(String::new, |origin| origin.chip(home));
    group.title = format!("Agent activity \u{b7} {chip}");
    group.sub = format!("{counts} \u{b7} the session's own commands and programs");
}

/// The list: severity groups, then agent activity, then dismissed alerts.
/// `order` holds indexes into `alerts`, sorted.
pub(super) fn items(alerts: &[Alert], order: &[usize], opts: &ListOpts) -> Vec<Item> {
    let mut out = Vec::new();
    let open = |at: &usize| !alerts[*at].state.is_dismissed();
    for severity in [Severity::High, Severity::Medium, Severity::Low] {
        let picks: Vec<usize> = (order.iter().copied())
            .filter(|at| open(at) && alerts[*at].severity == severity)
            .collect();
        if !picks.is_empty() {
            let label = sev_label(severity).to_uppercase();
            out.push(Item::Head(
                format!("{label} \u{b7} {}", picks.len()),
                severity.tone(),
            ));
            grouped(alerts, &picks, opts, &mut out);
        }
    }
    let agents: Vec<usize> = (order.iter().copied())
        .filter(|at| open(at) && is_agent(&alerts[*at]))
        .collect();
    if !agents.is_empty() {
        let label = match opts.mode {
            AgentMode::Show => "INFO",
            AgentMode::Group | AgentMode::Quiet => "AGENT ACTIVITY",
        };
        out.push(Item::Head(
            format!("{label} \u{b7} {}", agents.len()),
            Tone::Muted,
        ));
        grouped(alerts, &agents, opts, &mut out);
    } else if opts.hidden > 0 {
        let text = format!(
            "AGENT ACTIVITY \u{b7} {} hidden (Quiet, see Rules)",
            opts.hidden
        );
        out.push(Item::Head(text, Tone::Muted));
    }
    let gone: Vec<usize> = order.iter().copied().filter(|at| !open(at)).collect();
    if !gone.is_empty() {
        out.push(Item::Head(
            format!("DISMISSED \u{b7} {}", gone.len()),
            Tone::Muted,
        ));
        out.extend(gone.into_iter().map(Item::Row));
    }
    out
}

#[cfg(test)]
#[path = "ui_groups_tests.rs"]
mod tests;
