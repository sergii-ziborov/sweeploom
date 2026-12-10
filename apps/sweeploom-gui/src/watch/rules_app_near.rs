//! Near-miss names for `app.masquerade`: system names one edit away (W.3).

use super::super::allow::entries_named;

/// Short or common words that sit one edit away from a system name.
const COMMON: &[&str] = &[
    "service",
    "services",
    "taskhost",
    "update",
    "updater",
    "explore",
    "explorers",
    "runtime",
    "browser",
    "monitor",
    "helper",
    "install",
    "setup",
    "launcher",
    "manager",
    "server",
    "process",
    "control",
    "console",
    "wininet",
    "winlogo",
    "spooler",
    "dllhost",
    "conhost",
    "svchost",
    "winlogon",
    "wininit",
    "spoolsv",
    "taskhostw",
    "searchindex",
    "trustedinstall",
    "consoles",
    "hosting",
    "hostess",
    "network",
    "netlogon",
    "keyboard",
    "printer",
    "scanner",
    "player",
];
/// System names that near-miss checks compare against (7+ characters).
const NEAR: &[&str] = &[
    "svchost",
    "winlogon",
    "services",
    "wininit",
    "spoolsv",
    "taskhostw",
    "dllhost",
    "conhost",
    "runtimebroker",
    "explorer",
    "searchindexer",
    "trustedinstaller",
    "windowserver",
    "loginwindow",
    "kernel_task",
];

/// Optimal string alignment distance, capped: returns 2 for "2 or more".
fn distance_le1(a: &str, b: &str) -> bool {
    let (a, b): (Vec<char>, Vec<char>) = (a.chars().collect(), b.chars().collect());
    if a.len().abs_diff(b.len()) > 1 {
        return false;
    }
    let mut row: Vec<Vec<usize>> = vec![vec![0; b.len() + 1]; a.len() + 1];
    for (i, slot) in row.iter_mut().enumerate() {
        slot[0] = i;
    }
    for (j, slot) in row[0].iter_mut().enumerate() {
        *slot = j;
    }
    for i in 1..=a.len() {
        for j in 1..=b.len() {
            let cost = usize::from(a[i - 1] != b[j - 1]);
            let mut best = (row[i - 1][j] + 1)
                .min(row[i][j - 1] + 1)
                .min(row[i - 1][j - 1] + cost);
            if i > 1 && j > 1 && a[i - 1] == b[j - 2] && a[i - 2] == b[j - 1] {
                best = best.min(row[i - 2][j - 2] + 1);
            }
            row[i][j] = best;
        }
    }
    row[a.len()][b.len()] <= 1
}

/// The system name `norm` imitates, if it is one edit away from one.
pub(crate) fn near_miss(norm: &str) -> Option<&'static str> {
    if norm.chars().count() < 7 || COMMON.contains(&norm) || !entries_named(norm).is_empty() {
        return None;
    }
    NEAR.iter()
        .copied()
        .find(|name| *name != norm && distance_le1(norm, name))
}
