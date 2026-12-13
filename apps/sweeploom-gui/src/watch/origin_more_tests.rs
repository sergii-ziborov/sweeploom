//! Attribution limits: who may anchor a session, what a helper tool can and
//! cannot do, work folders, secrets, and findings that wait for a signature.

use sweeploom_core::ProcessKey;
use sweeploom_procio::Signature;

use super::tests::{BYPASS, CLAUDE, PS, aged, claude, cmdline, tree};
use super::*;
use crate::watch::finding::Finding;
use crate::watch::fixtures::{Bench, Build, at, demo, proc};
use crate::watch::memory::ms;
use crate::watch::types::Severity;

const NODE: &str = r"%L%\Programs\nodejs\node.exe";

#[test]
fn a_valid_signature_of_another_publisher_does_not_make_a_session() {
    let mut bench = Bench::new();
    let copied = r"%L%\Claude-Data\claude_1\claude-code\foreign\claude.exe";
    bench.sample(0, &tree(copied));
    let alert = cmdline(&bench)[0];
    assert_eq!(alert.severity, Severity::Medium);
    let origin = alert.origin.as_ref().expect("still names the session");
    assert!(!origin.trusted);
    assert_eq!(origin.chain[2].trust, Trust::Foreign);
    assert_eq!(
        origin.chain[2].publisher.as_deref(),
        Some("Other Vendor, Inc.")
    );
    assert!(origin.chain[2].trust.warns());
}

#[test]
fn a_program_is_not_built_by_the_folder_it_runs_in() {
    let mut all = tree(CLAUDE);
    let mut evil = aged(proc(13, "evil.exe", Some(r"%L%\Temp\x\evil.exe")), 6000)
        .child_of(&all[2])
        .runtime(120);
    evil.cwd = Some(demo(r"%L%\Temp\x").into());
    all.push(evil);
    let mut bench = Bench::new();
    bench.sample(0, &all);
    let alert = bench.alerts("app.temp_exe")[0];
    assert_eq!(alert.severity, Severity::Low);
    let origin = alert.origin.as_ref().expect("session named");
    assert!(!origin.built && !origin.trusted);
    assert_eq!(origin.chain[0].trust, Trust::Unknown);
}

/// node.exe running vite, started by `parent` if any, then powershell.
fn dev_server(
    parent: Option<&sweeploom_core::ProcessSnapshot>,
) -> Vec<sweeploom_core::ProcessSnapshot> {
    let line = format!("{NODE} ./node_modules/vite/bin/vite.js");
    let mut node = aged(proc(20, "node.exe", Some(NODE)), 8000).cmd(&line);
    if let Some(parent) = parent {
        node = node.child_of(parent);
    }
    let ps = aged(proc(21, "powershell.exe", Some(PS)), 7000)
        .cmd(BYPASS)
        .child_of(&node);
    vec![node, ps]
}

#[test]
fn a_dev_server_names_the_origin_but_never_calms_the_alert() {
    let mut bench = Bench::new();
    bench.sample(0, &dev_server(None));
    let alert = cmdline(&bench)[0];
    assert_eq!(alert.severity, Severity::Medium);
    assert!(!bench.watch.book.actor_key(alert.id).contains("agent:"));
    let origin = alert.origin.as_ref().expect("named");
    assert_eq!(origin.tool, "Dev server");
    assert!(origin.helper() && origin.trusted);
    assert!(
        origin
            .chip(std::path::Path::new("~"))
            .starts_with("Started by Dev server")
    );
    assert!(origin.verdict().contains("helper tool"));
    // The same dev server under a real session is the session's activity.
    let session = claude(CLAUDE);
    let mut under = vec![session.clone()];
    under.extend(dev_server(Some(&session)));
    let mut bench = Bench::new();
    bench.sample(0, &under);
    let alert = cmdline(&bench)[0];
    assert_eq!(alert.severity, Severity::Info);
    assert_eq!(
        alert.origin.as_ref().map(|o| o.tool.as_str()),
        Some("Claude Code")
    );
}

#[test]
fn a_sessions_own_info_alerts_mark_nothing_and_fill_no_header_chip() {
    let all = tree(CLAUDE);
    let mut bench = Bench::new();
    bench.sample(0, &all);
    assert_eq!(cmdline(&bench)[0].severity, Severity::Info);
    let key = all[2].key;
    let watch = &bench.watch;
    assert!(watch.mark_process(key).is_none());
    assert!(watch.mark_app("powershell.exe").is_none());
    assert!(
        watch
            .alerts_for(crate::watch::Query::Process(&[key]))
            .is_empty()
    );
    assert!(watch.flow_alert(key, None, None).is_none());
}

fn finding(rule: &'static str, severity: Severity, key: ProcessKey, target: &str) -> Finding {
    let mut finding = Finding::unknown(rule, severity, target.to_owned(), "title".to_owned());
    finding.proc = Some(key);
    finding
}

fn run(bench: &Bench, held: &mut Held, mut list: Vec<Finding>, secs: u64) -> Vec<Finding> {
    let (places, mem) = (&bench.watch.places, &bench.watch.mem);
    attribute(&mut list, held, places, mem, ms(at(secs)));
    list
}

/// A bench that has seen the claude tree, the powershell key and claude's path.
fn seen() -> (Bench, ProcessKey, String) {
    let all = tree(CLAUDE);
    let mut bench = Bench::new();
    bench.sample(0, &all);
    let key = all[2].key;
    let canon = bench.watch.mem.lineage.chain(key)[2].1.exe_c.clone();
    (bench, key, canon.expect("canonical path"))
}

#[test]
fn rules_about_secrets_and_high_alerts_keep_their_level_inside_a_session() {
    let (bench, key, _) = seen();
    let list = vec![
        finding("file.install_script", Severity::Medium, key, "a"),
        finding("file.ssh_keys", Severity::Medium, key, "b"),
        finding("app.cmdline", Severity::High, key, "c"),
        finding("app.cmdline", Severity::Medium, key, "d"),
    ];
    let out = run(&bench, &mut Held::default(), list, 1);
    let severities: Vec<Severity> = out.iter().map(|f| f.severity).collect();
    assert_eq!(
        severities,
        [
            Severity::Medium,
            Severity::Medium,
            Severity::High,
            Severity::Info
        ]
    );
    assert!(
        out.iter()
            .all(|f| f.origin.as_ref().is_some_and(|o| o.trusted))
    );
}

#[test]
fn only_findings_attribution_may_lower_wait_for_a_signature() {
    let (mut bench, key, canon) = seen();
    bench.watch.mem.sigs.hold(&canon, ms(at(1)));
    let mut held = Held::default();
    let list = vec![
        finding("app.cmdline", Severity::Medium, key, "calm"),
        finding("app.cmdline", Severity::High, key, "high"),
        finding("file.wallet", Severity::Medium, key, "secret"),
    ];
    let out = run(&bench, &mut held, list, 2);
    // The High and the secret one are out at once, unlowered and unconfirmed.
    let targets: Vec<&str> = out.iter().map(|f| f.target.as_str()).collect();
    assert_eq!(targets, ["high", "secret"]);
    for finding in &out {
        let origin = finding.origin.as_ref().expect("session named");
        assert!(!origin.trusted);
        assert_eq!(origin.chain[2].trust, Trust::Checking);
    }
    assert_eq!(held.len(), 1);
    // The same finding again does not queue twice.
    let again = vec![finding("app.cmdline", Severity::Medium, key, "calm")];
    assert!(run(&bench, &mut held, again, 3).is_empty());
    assert_eq!(held.len(), 1);
    // The answer comes: the waiting finding is judged, as the session's own.
    let valid = Signature::Valid("Anthropic, PBC".to_owned());
    bench.watch.mem.sigs.answer(&canon, valid, ms(at(4)));
    let out = run(&bench, &mut held, Vec::new(), 5);
    assert_eq!(out.len(), 1);
    assert_eq!(out[0].severity, Severity::Info);
    assert!(out[0].actor_key.ends_with("|agent:claude code"));
    assert_eq!(held.len(), 0);
}

#[test]
fn a_finding_never_waits_longer_than_the_signature_check_may_take() {
    let (mut bench, key, canon) = seen();
    bench.watch.mem.sigs.hold(&canon, ms(at(1)));
    let mut held = Held::default();
    let list = vec![finding("app.cmdline", Severity::Medium, key, "calm")];
    assert!(run(&bench, &mut held, list, 2).is_empty());
    // No answer ever came: the check counts as failed and the alert is raised.
    let out = run(&bench, &mut held, Vec::new(), 200);
    assert_eq!(out.len(), 1);
    assert_eq!(out[0].severity, Severity::Medium);
    assert!(out[0].origin.as_ref().is_some_and(|o| !o.trusted));
    assert_eq!(held.len(), 0);
}
