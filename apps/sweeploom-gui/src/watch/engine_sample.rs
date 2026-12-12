//! Per-sample helpers of the engine: sample gaps, the lineage and signature
//! bookkeeping, and the actors with open file alerts.

use std::time::SystemTime;

use sweeploom_core::ProcessSnapshot;

use super::super::SampleInfo;
use super::super::allow::Identity;
use super::super::connlog::RETAIN;
use super::super::memory::ms;
use super::super::procs::Procs;
use super::super::types::Family;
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

    /// Record ancestry and ask for the signatures trust may rest on: known
    /// apps and programs in per-user install folders. OS programs are trusted
    /// by their protected folder and are not checked.
    pub(super) fn track(&mut self, processes: &[ProcessSnapshot], procs: &Procs, now: SystemTime) {
        let now_ms = ms(now);
        self.mem.sigs.poll(now_ms);
        self.mem.lineage.record(processes, procs, now);
        for proc in &procs.list {
            let (Some(canon), Some(real)) = (&proc.exe_c, &proc.exe) else {
                continue;
            };
            let known = matches!(proc.ident, Identity::Verified(_));
            if !proc.system && (known || self.places.per_user_install(canon)) {
                self.mem.sigs.ask(canon, real, now_ms);
            }
        }
    }

    /// Actor keys with an open file alert, for the rotation pick order.
    pub(super) fn alerted(&self) -> Vec<String> {
        self.book
            .alerts
            .iter()
            .filter(|alert| alert.rule.family == Family::Files && !alert.state.is_dismissed())
            .map(|alert| self.book.actor_key(alert.id).to_owned())
            .collect()
    }
}
