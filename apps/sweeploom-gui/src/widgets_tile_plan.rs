//! Pure plan for a metric tile: which parts fit in a card of a given inner
//! height. Nothing here touches egui, so the rules are easy to sweep in tests.

/// Measured heights of the text rows, in points.
#[derive(Clone, Copy, Debug)]
pub(crate) struct TileHeights {
    /// The value in its normal size.
    pub value: f32,
    /// The value in its tight size.
    pub value_tight: f32,
    /// The supporting line.
    pub sub: f32,
}

/// The chart a tile can draw.
#[derive(Clone, Copy, Debug, PartialEq)]
pub(crate) enum ChartKind {
    /// No room, or none wanted.
    None,
    /// A thin bar.
    Meter,
    /// A sparkline of this height.
    Spark(f32),
}

impl ChartKind {
    /// Height the chart takes, zero for none.
    pub(crate) fn height(self) -> f32 {
        match self {
            Self::None => 0.0,
            Self::Meter => METER_H,
            Self::Spark(h) => h,
        }
    }
}

/// What the tile wants to show under its text.
#[derive(Clone, Copy, Debug, PartialEq)]
pub(crate) enum VizKind {
    /// Text only.
    None,
    /// A ratio bar.
    Meter,
    /// A series: a sparkline, or a meter when short of room.
    Trend,
}

/// What fits in a card.
#[derive(Clone, Copy, Debug, PartialEq)]
pub(crate) struct TilePlan {
    /// The value uses its tight size and the sub line moves to a tooltip.
    pub tight: bool,
    /// Show the supporting line.
    pub show_sub: bool,
    /// The chart under the text.
    pub chart: ChartKind,
}

/// Label row height.
pub(crate) const LABEL_H: f32 = 16.0;
/// Gap between stacked rows.
pub(crate) const SPACING: f32 = 2.0;
/// Gap between the label and the value, and between the text and the chart.
pub(crate) const CHART_GAP: f32 = 4.0;
/// Meter height.
pub(crate) const METER_H: f32 = 6.0;
/// Shortest sparkline worth drawing.
pub(crate) const SPARK_MIN: f32 = 16.0;
/// Tallest sparkline.
pub(crate) const SPARK_MAX: f32 = 24.0;

/// Height of label, value and sub line stacked.
pub(crate) fn stack_h(h: &TileHeights) -> f32 {
    LABEL_H + SPACING + CHART_GAP + SPACING + h.value + SPACING + h.sub
}

/// The chart that fits in `room` points below the text. The gap above the
/// chart is part of the test, not of the chart.
pub(crate) fn chart_for(room: f32, viz: VizKind) -> ChartKind {
    let meter = room >= CHART_GAP + METER_H;
    match viz {
        VizKind::None => ChartKind::None,
        VizKind::Trend if room >= CHART_GAP + SPARK_MIN => {
            ChartKind::Spark((room - CHART_GAP).min(SPARK_MAX))
        }
        VizKind::Trend | VizKind::Meter if meter => ChartKind::Meter,
        VizKind::Trend | VizKind::Meter => ChartKind::None,
    }
}

/// Decide what a card with `inner_h` points inside its padding shows.
pub(crate) fn plan(inner_h: f32, h: &TileHeights, viz: VizKind) -> TilePlan {
    let stack = stack_h(h);
    let show_sub = inner_h >= stack;
    let chart = if show_sub {
        chart_for(inner_h - stack, viz)
    } else {
        ChartKind::None
    };
    TilePlan {
        tight: !show_sub,
        show_sub,
        chart,
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    const H: TileHeights = TileHeights {
        value: 30.0,
        value_tight: 26.0,
        sub: 15.0,
    };

    #[test]
    fn stack_adds_up() {
        assert_eq!(stack_h(&H), 16.0 + 2.0 + 4.0 + 2.0 + 30.0 + 2.0 + 15.0);
    }

    #[test]
    fn short_cards_are_tight_without_a_chart() {
        let p = plan(stack_h(&H) - 0.5, &H, VizKind::Trend);
        assert!(p.tight && !p.show_sub);
        assert_eq!(p.chart, ChartKind::None);
    }

    #[test]
    fn trend_steps_from_none_to_meter_to_spark() {
        let base = stack_h(&H);
        assert_eq!(plan(base, &H, VizKind::Trend).chart, ChartKind::None);
        assert_eq!(plan(base + 9.9, &H, VizKind::Trend).chart, ChartKind::None);
        assert_eq!(
            plan(base + 10.0, &H, VizKind::Trend).chart,
            ChartKind::Meter
        );
        assert_eq!(
            plan(base + 20.0, &H, VizKind::Trend).chart,
            ChartKind::Spark(16.0)
        );
        assert_eq!(
            plan(base + 100.0, &H, VizKind::Trend).chart,
            ChartKind::Spark(SPARK_MAX)
        );
    }

    #[test]
    fn meter_and_none_never_grow() {
        let base = stack_h(&H);
        assert_eq!(
            plan(base + 50.0, &H, VizKind::Meter).chart,
            ChartKind::Meter
        );
        assert_eq!(plan(base + 50.0, &H, VizKind::None).chart, ChartKind::None);
        assert_eq!(plan(base + 5.0, &H, VizKind::Meter).chart, ChartKind::None);
    }
}
