//! Per-sample helpers of the engine: sample gaps, the lineage and signature
//! bookkeeping, and the actors with open file alerts.

use std::time::SystemTime;

use sweeploom_core::ProcessSnapshot;

use super::super::allow::Identity;
use super::super::memory::ms;
use super::super::procs::Procs;
use super::super::types::Family;
use super::Watch;

impl Watch {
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
