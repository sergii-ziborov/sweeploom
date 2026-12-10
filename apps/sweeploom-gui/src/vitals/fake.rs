//! A fake host for tests and shots: a reading in place, no threads, no files.

use sweeploom_hostperf::fake::FakeSource;
use sweeploom_hostperf::{HostSource, Want};

use super::{HostNow, Vitals};
#[cfg(debug_assertions)]
use crate::app::SweepLoomApp;

impl Vitals {
    /// A fake host with a reading already in place, no threads, no files.
    pub(crate) fn for_tests() -> Self {
        let mut source = FakeSource::new(1);
        let want = Want {
            gpu: true,
            mem_detail: true,
            cpu_detail: true,
        };
        let first = source.read(want);
        let reading = source.read(want);
        let gap = reading.at_ms.saturating_sub(first.at_ms).max(1) as f64 / 1000.0;
        let rate = |now: u64, before: u64| now.saturating_sub(before) as f64 / gap;
        let (rx, tx) = (
            reading
                .net
                .iter()
                .zip(&first.net)
                .map(|(n, b)| rate(n.rx, b.rx))
                .sum(),
            reading
                .net
                .iter()
                .zip(&first.net)
                .map(|(n, b)| rate(n.tx, b.tx))
                .sum(),
        );
        let now = HostNow {
            rx_bps: rx,
            tx_bps: tx,
            net_spark: vec![(rx + tx) as f32; 60],
            gpu_spark: vec![reading.gpu.as_ref().map_or(0.0, |g| g.total_pct); 60],
            cpu_spark: vec![reading.cpu.total_pct.unwrap_or(0.0); 60],
            mem_spark: vec![50.0; 60],
            info: source.static_info(),
            adapters: source.net_detail(),
            proc_mem: source.process_memory(&[100, 200, 300]),
            reading,
        };
        Self {
            open: None,
            latest: Some(now),
            gpu_present: source.gpu_present(),
        }
    }
}

/// Shots: put a fake host with history in place.
#[cfg(debug_assertions)]
pub(crate) fn inject_fake(app: &mut SweepLoomApp) {
    app.vitals = Vitals::for_tests();
}
