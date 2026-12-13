//! The rows cache: rebuilt on epoch, sort and filter changes; kept while paused.

use std::sync::Arc;
use std::time::{Duration, UNIX_EPOCH};

use eframe::egui;

use super::ctx::NetCtx;
use super::fixtures;
use super::flow_history::FlowHistory;
use super::flow_rows::{FlowCol, FlowSort, Query, RowSet, rows_for};

fn query() -> Query {
    Query {
        filter: String::new(),
        loopback: true,
        closed: true,
        listeners: true,
        sort: FlowSort::default(),
    }
}

fn history() -> FlowHistory {
    let at = UNIX_EPOCH + Duration::from_secs(1_800_000_000);
    fixtures::history_at(&fixtures::owners(), false, at)
}

fn fetch(ui: &egui::Ui, history: &FlowHistory, query: &Query, paused: bool) -> Arc<RowSet> {
    let ctx = NetCtx::new(history, None, None);
    rows_for(ui, egui::Id::new("rows-cache-test"), &ctx, query, paused)
}

fn in_ui(run: impl FnOnce(&egui::Ui)) {
    let mut run = Some(run);
    let ctx = egui::Context::default();
    let _ = ctx.run(egui::RawInput::default(), |c| {
        egui::CentralPanel::default().show(c, |ui| {
            if let Some(run) = run.take() {
                run(ui);
            }
        });
    });
}

#[test]
fn rows_are_reused_until_the_epoch_sort_or_filter_changes() {
    in_ui(|ui| {
        let mut history = history();
        let base = query();
        let first = fetch(ui, &history, &base, false);
        assert!(Arc::ptr_eq(&first, &fetch(ui, &history, &base, false)));
        let sorted = Query {
            sort: FlowSort {
                col: FlowCol::Remote,
                desc: true,
            },
            ..base.clone()
        };
        let by_remote = fetch(ui, &history, &sorted, false);
        assert!(!Arc::ptr_eq(&first, &by_remote));
        let filtered = Query {
            filter: "port:443".to_owned(),
            ..sorted.clone()
        };
        let narrowed = fetch(ui, &history, &filtered, false);
        assert!(!Arc::ptr_eq(&by_remote, &narrowed));
        assert!(narrowed.rows.len() < by_remote.rows.len());
        let kept = fetch(ui, &history, &filtered, false);
        history.ingest_at(
            history.now().unwrap() + Duration::from_secs(5),
            std::iter::empty(),
        );
        let rebuilt = fetch(ui, &history, &filtered, false);
        assert!(Arc::ptr_eq(&narrowed, &kept));
        assert!(!Arc::ptr_eq(&kept, &rebuilt));
    });
}

#[test]
fn a_paused_view_keeps_its_rows_across_samples() {
    in_ui(|ui| {
        let mut history = history();
        let frozen = fetch(ui, &history, &query(), true);
        history.ingest_at(
            history.now().unwrap() + Duration::from_secs(5),
            std::iter::empty(),
        );
        assert!(Arc::ptr_eq(&frozen, &fetch(ui, &history, &query(), true)));
        assert!(!Arc::ptr_eq(&frozen, &fetch(ui, &history, &query(), false)));
    });
}

#[test]
fn a_replaced_history_never_matches_an_old_cache_entry() {
    in_ui(|ui| {
        let first = history();
        let second = history();
        assert_ne!(first.epoch, second.epoch);
        let old = fetch(ui, &first, &query(), false);
        assert!(!Arc::ptr_eq(&old, &fetch(ui, &second, &query(), false)));
    });
}
