//! The cores card of a past moment, built from the timeline's per-core series.

use sweeploom_process::CoreSplit;
use sweeploom_rewind::Tail;

use std::collections::VecDeque;

use super::CoreHistory;

fn finite(values: &[f32]) -> VecDeque<f32> {
    values
        .iter()
        .map(|v| if v.is_finite() { *v } else { 0.0 })
        .collect()
}

impl CoreHistory {
    /// The history ending at a past moment: the 60 frames the timeline kept.
    #[must_use]
    pub fn from_tail(tail: &Tail, split: Option<CoreSplit>, physical: Option<usize>) -> Self {
        Self {
            stamp: None,
            total: finite(&tail.cpu),
            cores: tail.cores.iter().map(|core| finite(core)).collect(),
            split,
            physical,
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn the_series_become_the_history_in_order() {
        let tail = Tail {
            cpu: vec![10.0, 20.0],
            cores: vec![vec![1.0, 2.0], vec![f32::NAN, 4.0]],
            ..Tail::default()
        };
        let history = CoreHistory::from_tail(&tail, None, Some(2));
        assert_eq!(
            history.total.iter().copied().collect::<Vec<_>>(),
            [10.0, 20.0]
        );
        assert_eq!(history.cores.len(), 2);
        assert_eq!(history.now(0), 2.0);
        assert_eq!(history.now(1), 4.0);
        assert_eq!(history.cores[1].front().copied(), Some(0.0));
        assert_eq!(history.physical, Some(2));
    }
}
