use super::*;

fn seg(value: f64) -> Segment {
    Segment {
        label: String::new(),
        value,
        detail: String::new(),
        color: egui::Color32::GRAY,
    }
}

fn bar() -> egui::Rect {
    egui::Rect::from_min_max(egui::pos2(20.0, 0.0), egui::pos2(320.0, 12.0))
}

#[test]
fn a_click_hits_the_segment_that_is_drawn() {
    let mut segments: Vec<Segment> = (0..10).map(|_| seg(0.4)).collect();
    segments.insert(3, seg(0.0));
    segments.push(seg(900.0));
    let values: Vec<f64> = segments.iter().map(|s| s.value).collect();
    let rects =
        widgets::segment_rects(bar(), &values, widgets::SEGMENT_GAP, widgets::SEGMENT_MIN_W);
    for (index, part) in rects.iter().enumerate() {
        match part {
            Some(part) => assert_eq!(segment_at(bar(), &segments, part.center().x), Some(index)),
            None => assert_ne!(segment_at(bar(), &segments, bar().center().x), Some(index)),
        }
    }
}

#[test]
fn an_empty_bar_hits_nothing() {
    assert_eq!(segment_at(bar(), &[seg(0.0)], 100.0), None);
}
