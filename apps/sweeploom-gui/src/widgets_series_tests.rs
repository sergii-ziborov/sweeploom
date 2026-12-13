use super::*;

#[test]
fn nice_max_picks_1_2_2_5_and_5_times_a_power_of_ten() {
    let table = [
        (0.0, 1.0),
        (0.3, 0.5),
        (1.0, 1.0),
        (1.2, 2.0),
        (2.1, 2.5),
        (2.6, 5.0),
        (7.0, 10.0),
        (11.0, 20.0),
        (23.0, 25.0),
        (48.0, 50.0),
        (100.0, 100.0),
        (101.0, 200.0),
        (4_300.0, 5_000.0),
    ];
    for (input, want) in table {
        assert!(
            (nice_max(input) - want).abs() < want * 1e-4,
            "{input}: {}",
            nice_max(input)
        );
    }
    assert_eq!(nice_max(f32::NAN), 1.0);
    assert_eq!(nice_max(-4.0), 1.0);
}

#[test]
fn byte_axes_use_1_2_5_times_a_power_of_1024() {
    let kib = 1024.0_f32;
    let table = [
        (700.0, 1.0 * kib),
        (1_536.0, 2.0 * kib),
        (3.0 * kib * kib, 5.0 * kib * kib),
        (6.0 * kib * kib, 10.0 * kib * kib),
        (300.0 * kib * kib, 500.0 * kib * kib),
        (900.0 * kib * kib, kib * kib * kib),
    ];
    for (input, want) in table {
        assert!(
            (nice_max_bytes(input) - want).abs() < want * 1e-4,
            "{input}: {}",
            nice_max_bytes(input)
        );
    }
    assert_eq!(nice_max_bytes(0.0), 1.0);
}

#[test]
fn y_ticks_label_in_the_unit_of_the_axis() {
    let ticks = y_ticks(100.0, Unit::Percent);
    assert_eq!(ticks.len(), 5);
    assert_eq!((ticks[0].1.as_str(), ticks[4].1.as_str()), ("0 %", "100 %"));
    assert_eq!(unit_label(Unit::Millis, 2.0), "2.0 ms");
    assert_eq!(unit_label(Unit::Celsius, 41.2), "41 °C");
    assert_eq!(unit_label(Unit::Count, 1500.0), "1.5k");
    assert_eq!(unit_label(Unit::Count, 12.0), "12");
    assert!(unit_label(Unit::BytesPerSec, 5.0 * 1_048_576.0).ends_with("/s"));
}

#[test]
fn time_ticks_fit_a_minute_a_day_and_a_week_at_two_widths() {
    // 2026-12-10 12:00:00 UTC is a Thursday.
    let end = 1_796_904_000.0;
    for width in [300.0, 900.0] {
        let minute = t_ticks_in(end - 60.0, end, width, 0);
        assert!(
            minute.len() >= 2 && minute.len() <= 7,
            "{width}: {minute:?}"
        );
        assert!(
            minute
                .iter()
                .all(|(_, label)| label.len() == 8 && label.matches(':').count() == 2)
        );
        let day = t_ticks_in(end - 86_400.0, end, width, 0);
        assert!(day.len() >= 2 && day.len() <= 13, "{width}: {day:?}");
        assert!(day.iter().all(|(_, label)| label.len() == 5), "{day:?}");
        let week = t_ticks_in(end - 7.0 * 86_400.0, end, width, 0);
        assert!(week.len() >= 3 && week.len() <= 8, "{width}: {week:?}");
        assert!(
            week.iter().all(|(_, label)| label.contains(' ')),
            "{week:?}"
        );
    }
    let week = t_ticks_in(end - 7.0 * 86_400.0, end, 900.0, 0);
    assert_eq!(week.last().unwrap().1, "Thu 10");
    let local = t_ticks_in(end - 3_600.0, end, 900.0, 2 * 3600);
    assert!(
        local
            .iter()
            .all(|(t, _)| (*t as i64 + 7200) % 600 == 0 || (*t as i64 + 7200) % 300 == 0)
    );
    assert_eq!(local[0].1.split(':').next().unwrap(), "13");
}

#[test]
fn a_single_point_spike_survives_downsampling() {
    let mut points: Vec<(f64, Option<f32>)> =
        (0..10_000).map(|i| (f64::from(i), Some(1.0))).collect();
    points[4321].1 = Some(99.0);
    let out = minmax_downsample(&points, 200);
    assert_eq!(out.len(), 200);
    assert!(out.iter().any(|(_, r)| r.is_some_and(|(_, hi)| hi == 99.0)));
    assert!(out.iter().filter_map(|(_, r)| *r).all(|(lo, _)| lo == 1.0));
    let few = minmax_downsample(&points[..5], 200);
    assert_eq!(few.len(), 5);
    assert!(minmax_downsample(&points, 0).is_empty() && minmax_downsample(&[], 5).is_empty());
    let holes: Vec<(f64, Option<f32>)> = (0..400).map(|i| (f64::from(i), None)).collect();
    assert!(
        minmax_downsample(&holes, 40)
            .iter()
            .all(|(_, r)| r.is_none())
    );
}

#[test]
fn gaps_and_long_jumps_break_lines() {
    let points = [
        (0.0, Some(1.0)),
        (1.0, Some(2.0)),
        (2.0, None),
        (3.0, Some(3.0)),
        (4.0, Some(4.0)),
        (9.0, Some(5.0)),
    ];
    let split = runs(&points, 1.0);
    assert_eq!(split.len(), 3);
    assert_eq!(split[0], [(0.0, 1.0), (1.0, 2.0)]);
    assert_eq!(split[1], [(3.0, 3.0), (4.0, 4.0)]);
    assert_eq!(split[2], [(9.0, 5.0)]);
    assert_eq!(
        runs(&points, 10.0).len(),
        2,
        "only the None breaks it when steps are long"
    );
    assert!(runs(&[], 1.0).is_empty());
}

#[test]
fn a_chart_draws_inside_a_frame_and_reports_hover_and_clicks() {
    use eframe::egui::{Context, Event, Id, PointerButton, Pos2, RawInput, Rect, vec2};
    let ctx = Context::default();
    crate::theme::apply(&ctx, crate::prefs::ThemeMode::Dark, 1.0);
    let points: Vec<(f64, Option<f32>)> = (0..60)
        .map(|i| (1_000.0 + f64::from(i), Some(i as f32)))
        .collect();
    let lines = [Line {
        label: "CPU",
        color: Color32::LIGHT_BLUE,
        style: Style::Area,
        points: &points,
    }];
    let chart = TimeChart {
        lines: &lines,
        t0: 1_000.0,
        t1: 1_060.0,
        step_s: 1.0,
        y_max: Some(100.0),
        unit: Unit::Percent,
        thresholds: &[Threshold {
            value: 80.0,
            color: Color32::RED,
            label: "limit",
        }],
        marks: &[(1_030.0, "scan")],
        ribbon: Some(&points),
    };
    let event = std::cell::Cell::new(None);
    let frame = |ctx: &Context, input: RawInput| {
        ctx.run(input, |ctx| {
            egui::CentralPanel::default().show(ctx, |ui| {
                event.set(time_chart(ui, Id::new("chart"), &chart, vec2(400.0, 200.0)));
            });
        })
    };
    let screen = Rect::from_min_size(Pos2::ZERO, vec2(800.0, 600.0));
    let base = || RawInput {
        screen_rect: Some(screen),
        ..RawInput::default()
    };
    let out = frame(&ctx, base());
    assert!(out.shapes.len() > 5);
    assert_eq!(event.get(), None, "no pointer, no event");
    let at = Pos2::new(240.0, 90.0);
    let mut hover = base();
    hover.events.push(Event::PointerMoved(at));
    frame(&ctx, hover);
    assert!(
        matches!(event.get(), Some(ChartEvent::Hovered(t)) if t > 1_000.0 && t < 1_060.0),
        "{event:?}"
    );
    let mut click = base();
    click.events.extend([
        Event::PointerMoved(at),
        Event::PointerButton {
            pos: at,
            button: PointerButton::Primary,
            pressed: true,
            modifiers: Default::default(),
        },
        Event::PointerButton {
            pos: at,
            button: PointerButton::Primary,
            pressed: false,
            modifiers: Default::default(),
        },
    ]);
    frame(&ctx, click);
    assert!(
        matches!(event.get(), Some(ChartEvent::Clicked(_))),
        "{:?}",
        event.get()
    );
}

#[test]
fn a_time_label_at_either_edge_stays_inside_the_plot() {
    let at = super::paint::tick_left;
    assert!((at(50.0, 20.0, 0.0, 100.0) - 40.0).abs() < 1e-6);
    assert!((at(100.0, 30.0, 0.0, 100.0) - 70.0).abs() < 1e-6);
    assert!(at(2.0, 30.0, 0.0, 100.0).abs() < 1e-6);
}
