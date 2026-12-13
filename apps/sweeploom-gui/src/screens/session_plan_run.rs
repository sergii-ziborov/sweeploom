//! The planner's actions: select sessions for a target, and stop the planned ones.

use sweeploom_core::ProcessKey;
use sweeploom_session::{plan_free_ram, plan_quiet_workstation, plan_reduce_cpu};

use super::session_planned;
use crate::app::SweepLoomApp;

impl SweepLoomApp {
    /// Pre-select forgotten sessions until `free_ram_gb` is reached.
    pub fn plan_free_ram(&mut self) {
        let gb: f64 = self.targets.free_ram_gb.trim().parse().unwrap_or(0.0);
        let target = crate::format::UNIT.gigabytes(gb);
        apply_ids(self, plan_free_ram(&self.sessions, target), target == 0);
    }

    /// Pre-select forgotten sessions until combined CPU reaches `reduce_cpu`.
    pub fn plan_reduce_cpu(&mut self) {
        let target: f32 = self.targets.reduce_cpu.trim().parse().unwrap_or(0.0);
        apply_ids(self, plan_reduce_cpu(&self.sessions, target), target <= 0.0);
    }

    /// Pre-select forgotten sessions, protecting the current project and browsers.
    pub fn plan_quiet(&mut self) {
        apply_ids(
            self,
            plan_quiet_workstation(&self.sessions, self.current_project.as_ref()),
            false,
        );
    }

    /// Ask planned sessions to stop. Force-kill remains a second confirm.
    pub fn terminate_planned(&mut self) {
        // The execution chokepoint: planned keys may come from a past moment.
        if !crate::rewind::guard_present(self) {
            return;
        }
        let keys: Vec<ProcessKey> = self
            .sessions
            .iter()
            .filter(|session| session_planned(session, &self.planned_keys))
            .filter(|session| {
                !session.safety.terminate_disabled && !session.safety.assessment.is_blocked()
            })
            .flat_map(|session| session.processes.iter().copied())
            .collect();
        self.confirm_planned = false;
        if keys.is_empty() {
            self.action_message = Some("Nothing planned that is safe to stop.".to_owned());
            return;
        }
        let control = sweeploom_process::SysinfoProcessControl::new();
        self.action_message = Some(
            match sweeploom_process::stop_session_gracefully(&keys, &control) {
                Ok(()) => format!("Asked {} processes to stop.", keys.len()),
                Err(error) => format!("Stop failed: {error}"),
            },
        );
        self.pending_force = Some(keys);
        self.confirm_force = false;
    }
}

fn apply_ids(app: &mut SweepLoomApp, ids: Vec<sweeploom_core::SessionId>, bad_target: bool) {
    app.planned_keys.clear();
    app.confirm_planned = false;
    if bad_target {
        app.action_message = Some("Enter a size greater than 0.".to_owned());
        return;
    }
    for session in &app.sessions {
        if ids.contains(&session.id) {
            app.planned_keys.extend(session.processes.iter().copied());
        }
    }
    app.action_message = Some(format!("{} session(s) planned", ids.len()));
}
