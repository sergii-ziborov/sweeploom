//! Pure binning of the recorded series and events into one bar column per
//! pixel. Nothing here touches egui or the app, so it is tested directly.

use std::ops::Range;
use std::sync::Arc;

use sweeploom_rewind::{Event, EventKind, Level, SparkPoint};

/// The mark a column shows in the marker lane. Later variants win a column.
#[derive(Clone, Copy, Debug, PartialEq, Eq, PartialOrd, Ord)]
pub(super) enum Marker {
    /// A listener closed or a session ended.
    Ended,
    /// A low or informational alert.
    AlertLow,
    /// A developer or browser session started.
    SessionStart,
    /// A listener opened.
    ListenOpen,
    /// The timeline was cleared.
    Cleared,
    /// A medium alert.
    AlertMedium,
    /// A high alert.
    AlertHigh,
}

impl Marker {
    /// The marker of an event kind. Gaps, churn and tray moves draw as spans
    /// and strips, not as markers.
    pub(super) fn of(kind: EventKind) -> Option<Self> {
        match kind {
            EventKind::Alert(Level::High) => Some(Self::AlertHigh),
            EventKind::Alert(Level::Medium) => Some(Self::AlertMedium),
            EventKind::Alert(Level::Low) => Some(Self::AlertLow),
            EventKind::ListenOpen => Some(Self::ListenOpen),
            EventKind::SessionStart => Some(Self::SessionStart),
            EventKind::ListenClose | EventKind::SessionEnd => Some(Self::Ended),
            EventKind::Cleared => Some(Self::Cleared),
            EventKind::Gap | EventKind::Churn | EventKind::Tray => None,
        }
    }
}

/// One pixel column of the track.
#[derive(Clone, Debug, Default, PartialEq)]
pub(super) struct Bin {
    /// Highest CPU percent of the frames in the column.
    pub cpu: u8,
    /// Highest network rate.
    pub net: f32,
    /// Processes that started or exited in the column.
    pub churn: u32,
    /// Winning marker.
    pub top: Option<Marker>,
    /// The marker events of the column, as indexes into `Bins::events`.
    pub events: Range<usize>,
    /// At least one frame was recorded here.
    pub data: bool,
}

/// Everything the bar draws, for one window and width.
#[derive(Clone, Default)]
pub(super) struct Bins {
    /// Window start, unix ms.
    pub t0: u64,
    /// Window end, unix ms.
    pub t1: u64,
    /// One entry per pixel column.
    pub cols: Vec<Bin>,
    /// Every frame of the window, oldest first.
    pub points: Vec<SparkPoint>,
    /// Marker events of the window, oldest first.
    pub events: Vec<Event>,
    /// "Not recorded" spans.
    pub gaps: Vec<(u64, u64)>,
    /// Spans the window sat in the tray.
    pub hidden: Vec<(u64, u64)>,
    /// Largest network rate in the window.
    pub net_max: f32,
}

/// Opacity of a column of the churn strip: four changes make it solid.
pub(super) fn churn_alpha(count: u32) -> f32 {
    (count as f32 / 4.0).min(1.0)
}

/// Where the scrubber sits and how it looks.
#[derive(Clone, Copy, Debug, PartialEq)]
pub(super) struct Pin {
    /// Position along the track, 0 to 1.
    pub frac: f32,
    /// Hollow handle: the cursor is older than anything kept.
    pub hollow: bool,
}

/// The scrubber for `cursor`. A cursor before the window, or a shown moment
/// older than the oldest frame, pins it to the left edge with a hollow handle.
pub(super) fn pin(cursor: u64, (t0, t1): (u64, u64), older_than_kept: bool) -> Pin {
    let span = t1.saturating_sub(t0).max(1) as f32;
    let before = cursor < t0;
    Pin {
        frac: if before {
            0.0
        } else {
            ((cursor - t0) as f32 / span).min(1.0)
        },
        hollow: before || older_than_kept,
    }
}

impl Bins {
    /// Fraction along the window of `ms`, unclamped.
    pub(super) fn frac(&self, ms: u64) -> f32 {
        let span = self.t1.saturating_sub(self.t0).max(1) as f32;
        (ms as f32 - self.t0 as f32) / span
    }

    /// Where the memory cap cut the history, as a fraction of the window; none when the cut is outside it.
    pub(super) fn cut_frac(&self, cut: Option<u64>) -> Option<f32> {
        cut.map(|cut| self.frac(cut)).filter(|frac| *frac > 0.0)
    }

    /// Time at a fraction along the window.
    pub(super) fn ms_at(&self, frac: f32) -> u64 {
        let span = self.t1.saturating_sub(self.t0) as f32;
        self.t0 + (frac.clamp(0.0, 1.0) * span) as u64
    }

    /// The newest frame at or before `ms`, unless `ms` lies in a gap or the
    /// frame is too old to speak for it.
    pub(super) fn point_at(&self, ms: u64) -> Option<&SparkPoint> {
        if self
            .gaps
            .iter()
            .any(|(from, to)| (*from..*to).contains(&ms))
        {
            return None;
        }
        let index = self.points.partition_point(|point| point.at_ms <= ms);
        let point = self.points.get(index.checked_sub(1)?)?;
        (ms - point.at_ms <= SPEAKS_FOR_MS).then_some(point)
    }

    /// Whether the window was in the tray at `ms`.
    pub(super) fn hidden_at(&self, ms: u64) -> bool {
        self.hidden
            .iter()
            .any(|(from, to)| (*from..=*to).contains(&ms))
    }

    /// Whether no samples were taken at `ms`.
    pub(super) fn gap_at(&self, ms: u64) -> bool {
        self.gaps
            .iter()
            .any(|(from, to)| (*from..*to).contains(&ms))
    }

    /// Marker events within `radius` columns of `col`.
    pub(super) fn events_near(&self, col: usize, radius: usize) -> &[Event] {
        let (Some(low), Some(high)) = (
            self.cols.get(col.saturating_sub(radius)),
            self.cols
                .get((col + radius).min(self.cols.len().saturating_sub(1))),
        ) else {
            return &[];
        };
        &self.events[low.events.start..high.events.end.max(low.events.start)]
    }

    /// The marker event nearest to column `col`, within `radius` columns.
    pub(super) fn marker_near(&self, col: usize, radius: usize) -> Option<&Event> {
        let at = self.ms_at((col as f32 + 0.5) / self.cols.len().max(1) as f32);
        self.events_near(col, radius)
            .iter()
            .min_by_key(|event| event.at_ms.abs_diff(at))
    }
}

/// A frame this much older than the pointer no longer speaks for it (the
/// slowest cadence is the tray's 30 s).
const SPEAKS_FOR_MS: u64 = 40_000;

/// Bin `spark` and `events` over `[t0, t1]` into `width` columns.
pub(super) fn bins(
    spark: &[Arc<[SparkPoint]>],
    events: &[Arc<[Event]>],
    (t0, t1): (u64, u64),
    width: usize,
) -> Bins {
    let width = width.max(1);
    let span = u128::from(t1.saturating_sub(t0).max(1));
    let col_of = |ms: u64| -> Option<usize> {
        (t0..=t1)
            .contains(&ms)
            .then(|| ((u128::from(ms - t0) * width as u128 / span) as usize).min(width - 1))
    };
    let mut out = Bins {
        t0,
        t1,
        cols: vec![Bin::default(); width],
        ..Bins::default()
    };
    for point in spark.iter().flat_map(|chunk| chunk.iter()) {
        let Some(col) = col_of(point.at_ms) else {
            continue;
        };
        out.points.push(*point);
        let bin = &mut out.cols[col];
        bin.data = true;
        bin.cpu = bin.cpu.max(point.cpu);
        bin.net = bin.net.max(point.net_bps);
    }
    out.points.sort_by_key(|point| point.at_ms);
    out.net_max = out.cols.iter().fold(0.0, |max, bin| bin.net.max(max));
    let mut sorted: Vec<&Event> = events.iter().flat_map(|chunk| chunk.iter()).collect();
    sorted.sort_by_key(|event| event.at_ms);
    let mut tray = Vec::new();
    for event in sorted {
        match event.kind {
            EventKind::Gap => {
                let from = event.at_ms.saturating_sub(u64::from(event.count) * 1000);
                let (from, to) = (from.max(t0), event.at_ms.min(t1));
                if from < to {
                    out.gaps.push((from, to));
                }
            }
            EventKind::Tray => tray.push((event.at_ms, event.count > 0)),
            EventKind::Churn => {
                if let Some(col) = col_of(event.at_ms) {
                    out.cols[col].churn += u32::from(event.count);
                }
            }
            kind => {
                if Marker::of(kind).is_some() && col_of(event.at_ms).is_some() {
                    out.events.push(event.clone());
                }
            }
        }
    }
    out.hidden = hidden_spans(&tray, &out.points, (t0, t1));
    let mut next = 0;
    for (col, bin) in out.cols.iter_mut().enumerate() {
        let start = next;
        while out
            .events
            .get(next)
            .and_then(|event| col_of(event.at_ms))
            .is_some_and(|at| at <= col)
        {
            next += 1;
        }
        bin.events = start..next;
        bin.top = out.events[start..next]
            .iter()
            .filter_map(|event| Marker::of(event.kind))
            .max();
    }
    out
}

/// Spans between "went to the tray" and "is back". A span whose start fell out
/// of the event ring begins at the window start; one that never ended stops at
/// the first frame taken while the window was visible.
fn hidden_spans(
    tray: &[(u64, bool)],
    points: &[SparkPoint],
    (t0, t1): (u64, u64),
) -> Vec<(u64, u64)> {
    let mut spans = Vec::new();
    let mut start: Option<u64> = None;
    for &(at, hidden) in tray {
        match (hidden, start) {
            (true, None) => start = Some(at),
            (false, Some(from)) => {
                spans.push((from, at));
                start = None;
            }
            (false, None) => spans.push((t0, at)),
            (true, Some(_)) => {}
        }
    }
    if let Some(from) = start {
        let end = points
            .iter()
            .find(|point| point.at_ms > from && point.flags & 2 == 0)
            .map_or(t1, |point| point.at_ms);
        spans.push((from, end));
    }
    spans
        .into_iter()
        .map(|(from, to)| (from.max(t0), to.min(t1)))
        .filter(|(from, to)| from < to)
        .collect()
}

/// What decides whether cached bins are still good.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(super) struct Key {
    /// `Shared::generation`.
    pub generation: u64,
    /// Track width in pixels.
    pub width: usize,
    /// Window length in ms.
    pub window_ms: u64,
}
