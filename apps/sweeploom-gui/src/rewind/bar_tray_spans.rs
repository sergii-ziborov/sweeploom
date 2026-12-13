use sweeploom_rewind::SparkPoint;

/// Spans between "went to the tray" and "is back". A span whose start fell out
/// of the event ring begins at the window start; one that never ended stops at
/// the first frame taken while the window was visible.
pub(super) fn hidden_spans(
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
