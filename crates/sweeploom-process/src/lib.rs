//! Process snapshots built on `sysinfo`. CPU is measured over two refreshes.

#![cfg_attr(not(test), warn(missing_docs))]

mod classify;
mod control;
mod session_stop;
mod snapshot;

pub use classify::classify_process;
pub use control::SysinfoProcessControl;
pub use session_stop::{force_stop_session, still_running, stop_session_gracefully};
pub use snapshot::{
    CoreSplit, HostCpu, HostMemory, ProcessSampler, ProcessSnapshotSet, host_cpu, host_memory,
    provide_core_split, volume_space,
};

use sweeploom_core::{ProcessKey, ProcessSnapshot};

/// Look up a live snapshot by key, refusing PID reuse.
#[must_use]
pub fn find_process(processes: &[ProcessSnapshot], key: ProcessKey) -> Option<&ProcessSnapshot> {
    processes.iter().find(|process| process.key == key)
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::time::Duration;

    #[test]
    fn sampler_returns_self() {
        let mut sampler = ProcessSampler::new();
        let set = sampler.refresh(Duration::from_millis(150));
        assert!(
            set.processes
                .iter()
                .any(|process| process.pid == std::process::id()),
            "current process must appear in the snapshot"
        );
        assert!(set.total_rss_bytes > 0);
    }

    fn process(pid: u32, started: u64, parent: Option<u32>) -> ProcessSnapshot {
        let started_at = Some(std::time::UNIX_EPOCH + Duration::from_secs(started));
        ProcessSnapshot {
            key: ProcessKey::new(pid, started_at),
            pid,
            parent: parent.map(|pid| ProcessKey {
                pid,
                started_at_unix_ms: 0,
            }),
            name: format!("p{pid}"),
            exe: None,
            cwd: None,
            command: Vec::new(),
            started_at,
            runtime: Duration::ZERO,
            rss_bytes: 0,
            virtual_bytes: 0,
            cpu_percent: 0.0,
            accumulated_cpu_ms: 0,
            disk_read_delta: 0,
            disk_write_delta: 0,
            network: sweeploom_core::NetworkSnapshot::default(),
            project: None,
            session: None,
            safety_class: sweeploom_core::ProcessSafetyClass::Unknown,
        }
    }

    #[test]
    fn a_reused_parent_pid_is_not_taken_for_the_parent() {
        let mut set = ProcessSnapshotSet {
            captured_at: std::time::SystemTime::now(),
            processes: vec![
                process(10, 100, None),
                process(11, 200, Some(10)),
                // Pid 20 exited; a later process got the pid.
                process(20, 900, None),
                process(21, 300, Some(20)),
            ],
            memory: Default::default(),
            cpu: Default::default(),
            total_rss_bytes: 0,
        };
        set.resolve_parents();
        assert_eq!(set.processes[1].parent, Some(set.processes[0].key));
        assert_eq!(set.processes[3].parent, None);
    }
}
