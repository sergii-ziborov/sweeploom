//! Live resource rates derived from the samples SweepLoom already collects.

use std::time::Duration;

use sweeploom_core::LiveSession;
use sweeploom_hostperf::GpuNow;

use crate::netview::FlowHistory;

pub(crate) fn disk_rate(session: &LiveSession, elapsed: Option<Duration>) -> Option<(f64, f64)> {
    let seconds = elapsed?.as_secs_f64();
    if seconds <= 0.0 {
        return None;
    }
    Some((
        session.disk.read_bytes as f64 / seconds,
        session.disk.write_bytes as f64 / seconds,
    ))
}

pub(crate) fn network_rate(session: &LiveSession, history: &FlowHistory) -> Option<(f64, f64)> {
    sum_rate(
        &history
            .iter()
            .filter(|record| !record.is_closed() && session.processes.contains(&record.key.owner))
            .map(|record| record.last_rate)
            .collect::<Vec<_>>(),
    )
}

pub(crate) fn gpu_rate(session: &LiveSession, gpu: Option<&GpuNow>) -> Option<f32> {
    Some(
        gpu?.per_pid
            .iter()
            .filter(|process| session.processes.iter().any(|key| key.pid == process.pid))
            .map(|process| process.total_pct)
            .sum(),
    )
}

pub(crate) fn sum_rate(rates: &[Option<(f64, f64)>]) -> Option<(f64, f64)> {
    rates.iter().try_fold((0.0, 0.0), |(rx, tx), rate| {
        let (next_rx, next_tx) = (*rate)?;
        Some((rx + next_rx, tx + next_tx))
    })
}

#[cfg(test)]
#[path = "session_resources_tests.rs"]
mod tests;
