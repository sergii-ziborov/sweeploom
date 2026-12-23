use eframe::egui;

use super::super::disk_map_layout::{Opts, layout, radii};
use super::{Frame, Picked, in_sector, pick, polar};

fn frame() -> Frame {
    Frame {
        centre: egui::pos2(300.0, 300.0),
        radius: 200.0,
        rings: 3,
    }
}

#[test]
fn the_pointer_finds_the_hole_a_ring_arc_and_empty_space() {
    let report = sweeploom_disks::fake_tree::report('C').unwrap();
    let laid = layout(&report.tree, &Opts::for_radius(200.0, None));
    let frame = frame();
    assert_eq!(pick(&laid, frame, frame.centre), Some(Picked::Centre));
    assert_eq!(pick(&laid, frame, egui::pos2(900.0, 900.0)), None);
    let first = laid.arcs.iter().find(|arc| arc.ring == 0).unwrap();
    let (inner, outer) = radii(frame.radius, frame.rings)[0];
    let at = polar(
        frame.centre,
        (inner + outer) / 2.0,
        (first.start + first.end) / 2.0,
    );
    let Some(Picked::Arc(index)) = pick(&laid, frame, at) else {
        panic!("a point inside the first arc is on an arc");
    };
    assert_eq!(laid.arcs[index].label, first.label);
}

#[test]
fn the_whole_map_paints_without_a_panic_at_both_sizes() {
    let report = sweeploom_disks::fake_tree::report('D').unwrap();
    for radius in [120.0_f32, 300.0] {
        let opts = Opts::for_radius(radius, Some((1_000_000_000_000, 100_000_000_000)));
        let laid = layout(&report.tree, &opts);
        let ctx = egui::Context::default();
        crate::theme::apply(&ctx, crate::prefs::ThemeMode::Dark, 1.0);
        let _ = ctx.run(egui::RawInput::default(), |ctx| {
            egui::CentralPanel::default().show(ctx, |ui| {
                let frame = Frame {
                    centre: egui::pos2(320.0, 320.0),
                    radius,
                    rings: opts.rings,
                };
                super::draw(ui, frame, &laid, Some(Picked::Arc(0)));
                super::draw(ui, frame, &laid, Some(Picked::Centre));
            });
        });
        assert!(!laid.arcs.is_empty());
    }
}

#[test]
fn a_name_must_lie_inside_its_arc() {
    let centre = egui::pos2(0.0, 0.0);
    let (radii, angles) = ((100.0, 170.0), (-1.0_f32, 1.0_f32));
    let at = polar(centre, 135.0, 0.0);
    assert!(in_sector(centre, at, (40.0, 14.0), radii, angles));
    assert!(
        !in_sector(centre, at, (120.0, 14.0), radii, angles),
        "wider than the ring"
    );
    assert!(
        !in_sector(centre, at, (40.0, 400.0), radii, angles),
        "taller than the arc"
    );
}

#[test]
fn a_cut_name_keeps_four_letters_or_nothing() {
    let ctx = egui::Context::default();
    crate::theme::apply(&ctx, crate::prefs::ThemeMode::Dark, 1.0);
    let font = egui::FontId::proportional(11.0);
    let mut seen = Vec::new();
    let _ = ctx.run(egui::RawInput::default(), |ctx| {
        egui::CentralPanel::default().show(ctx, |ui| {
            let painter = ui.painter();
            let width = |text: &str| {
                painter
                    .layout_no_wrap(text.to_owned(), font.clone(), egui::Color32::WHITE)
                    .size()
                    .x
            };
            let ink = egui::Color32::WHITE;
            // Room for the whole name, for five letters and the ellipsis, for two, for none.
            seen.push(super::elide(
                painter,
                "Documents",
                font.clone(),
                ink,
                &|w| w <= 500.0,
            ));
            let five = width("Docum\u{2026}") + 0.1;
            seen.push(super::elide(
                painter,
                "Documents",
                font.clone(),
                ink,
                &|w| w <= five,
            ));
            let two = width("Do\u{2026}") + 0.1;
            seen.push(super::elide(
                painter,
                "Documents",
                font.clone(),
                ink,
                &|w| w <= two,
            ));
            seen.push(super::elide(
                painter,
                "Documents",
                font.clone(),
                ink,
                &|_| false,
            ));
            // A name of four letters or fewer is shown whole or not at all.
            seen.push(super::elide(painter, "Ab", font.clone(), ink, &|w| {
                w <= 500.0
            }));
        });
    });
    assert_eq!(seen, ["Documents", "Docum\u{2026}", "", "", "Ab"]);
}
