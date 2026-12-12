//! Tests of the generator popover placement and state.

use super::*;

const CONTENT: Rect = Rect::from_min_max(egui::pos2(0.0, 0.0), egui::pos2(880.0, 600.0));

fn anchor(x: f32, y: f32) -> Rect {
    Rect::from_min_size(egui::pos2(x, y), vec2(248.0, 28.0))
}

#[test]
fn under_the_field_when_it_fits_and_right_aligned_to_it() {
    let rect = popover_rect(anchor(300.0, 100.0), SIZE, CONTENT);
    assert_eq!(rect.top(), 132.0);
    assert_eq!(rect.right(), 548.0);
    assert_eq!(rect.size(), SIZE);
}

#[test]
fn above_the_field_at_the_bottom_edge() {
    let rect = popover_rect(anchor(300.0, 560.0), SIZE, CONTENT);
    assert_eq!(rect.bottom(), 556.0);
}

#[test]
fn clamped_inside_the_content_at_the_left_and_right_edges() {
    let left = popover_rect(anchor(0.0, 100.0), SIZE, CONTENT);
    assert_eq!(left.left(), 8.0);
    let right = popover_rect(anchor(700.0, 100.0), SIZE, CONTENT);
    assert_eq!(right.right(), 872.0);
}

#[test]
fn centred_when_neither_side_fits_and_at_the_top_edge_it_goes_below() {
    let short = Rect::from_min_max(egui::pos2(0.0, 0.0), egui::pos2(880.0, 400.0));
    let rect = popover_rect(anchor(300.0, 200.0), SIZE, short);
    assert_eq!(rect.center().y, 200.0);
    let top = popover_rect(anchor(300.0, 0.0), SIZE, CONTENT);
    assert_eq!(top.top(), 32.0);
}

#[test]
fn the_preview_counts_as_a_secret_only_while_open_and_filled() {
    let mut state = Gen::default();
    assert_eq!(state.preview_shown(), 0);
    state.target = Some(Target::Copy);
    state.preview = Zeroizing::new("x".into());
    assert_eq!(state.preview_shown(), 1);
    state.close();
    assert_eq!(state.preview_shown(), 0);
}
