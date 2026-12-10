//! Engine pieces moved out of `engine.rs` (frozen, W2-0): the sample gaps and the Watch 2 folds.

use std::time::SystemTime;

use sweeploom_process::ProcessSnapshotSet;

use super::super::SampleInfo;
use super::super::activity::SampleView;
use super::super::connlog::{LogKey, RETAIN};
use super::super::finding::Finding;
use super::super::procs::Procs;
use super::super::types::AlertId;
use super::super::wifi::WifiFacts;
use super::Watch;

impl Watch {
    /// Observed gap since the last sample, and the largest in 30 minutes.
    pub(super) fn gaps(&mut self, now: SystemTime, info: SampleInfo) -> (f32, f32) {
        let nominal = info.cadence.as_secs_f32().max(1.0);
        let gap = self
            .last_at
            .and_then(|last| now.duration_since(last).ok())
            .map_or(nominal, |gap| gap.as_secs_f32());
        self.gaps.push_back((now, gap));
        let window = |at: &SystemTime| now.duration_since(*at).is_ok_and(|age| age > RETAIN);
        while self.gaps.front().is_some_and(|(at, _)| window(at)) {
            self.gaps.pop_front();
        }
        let max = self
            .gaps
            .iter()
            .map(|(_, gap)| *gap)
            .fold(nominal, f32::max);
        (gap, max)
    }

    /// Judge one sample for activity spikes, and move the apps it wants watched closely into the
    /// hot set. when is (now, info, gap).
    pub(super) fn run_activity(
        &mut self,
        snapshot: &ProcessSnapshotSet,
        procs: &Procs,
        changed: &[LogKey],
        when: (SystemTime, SampleInfo, f32),
    ) -> Vec<Finding> {
        let (now, info, gap) = when;
        let found = self.activity.on_sample(&SampleView {
            now,
            info,
            gap,
            snapshot,
            procs,
            log: &self.log,
            changed,
            places: &self.places,
            mem: &self.mem,
            book: &self.book,
            off: &self.book.disabled,
        });
        for key in self.activity.nudges() {
            self.mem.nudged.insert(key, now);
        }
        found
    }

    /// Fold Wi-Fi findings into the book and keep their network facts with the alert.
    pub(super) fn fold_wifi(&mut self, items: Vec<(Finding, WifiFacts)>, now: SystemTime) {
        for (finding, facts) in items {
            let id = AlertId::new(finding.rule, &finding.actor_key, &finding.target);
            self.fold(finding, now);
            self.activity.keep_facts(id, facts);
        }
        self.book.trim();
    }
}
