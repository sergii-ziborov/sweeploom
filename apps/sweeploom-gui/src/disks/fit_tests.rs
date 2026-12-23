//! Fit tests of the four Disks tabs: drawn with fake data at the minimum page, a compact page and
//! the roomy page, no tab overflows or falls back to scrolling, and the trailing block takes the
//! rest. Also: an empty snapshot, a disk whose table could not be read and the store look.
//! Owner: D3.

use eframe::egui::{
    self, Context, Event, Frame, Modifiers, PointerButton, Pos2, RawInput, Rect, Shape, Vec2, vec2,
};
use sweeploom_disks::fake_data::{c_id, d_id};
use sweeploom_disks::{
    ClusterMap, DiskBackend, DiskError, DiskHealth, DiskId, DiskSnapshot, OpClass, SampleInput,
    Spot, VolumeId,
};

use crate::app::{SweepLoomApp, for_layout_tests};
use crate::disks::data::Data;
use crate::disks::{DisksView, Selection};
use crate::prefs::ThemeMode;
use crate::widgets::fit::{self, PageFit, TABLE_HEAD, TABLE_MIN, Tier};

const SIZES: [(Vec2, Tier); 3] = [
    (vec2(620.0, 512.0), Tier::Tight),
    (vec2(880.0, 620.0), Tier::Compact),
    (vec2(1100.0, 772.0), Tier::Roomy),
];

const VIEWS: [DisksView; 4] = [
    DisksView::Drives,
    DisksView::SpaceMap,
    DisksView::Layout,
    DisksView::Health,
];

/// The fake machine with its snapshot edited.
struct Tweaked {
    inner: sweeploom_disks::fake::FakeBackend,
    edit: fn(&mut DiskSnapshot),
}

impl DiskBackend for Tweaked {
    fn snapshot(&self) -> Result<DiskSnapshot, DiskError> {
        let mut snapshot = self.inner.snapshot()?;
        (self.edit)(&mut snapshot);
        Ok(snapshot)
    }

    fn health(&self, disk: &DiskId) -> Result<DiskHealth, DiskError> {
        self.inner.health(disk)
    }

    fn place(
        &self,
        input: &SampleInput,
        stop: &std::sync::atomic::AtomicBool,
        progress: &mut dyn FnMut(u32, u32),
    ) -> Result<ClusterMap, DiskError> {
        self.inner.place(input, stop, progress)
    }

    fn bitmap(&self, volume: &VolumeId) -> Result<ClusterMap, DiskError> {
        self.inner.bitmap(volume)
    }
}

fn app_with(edit: fn(&mut DiskSnapshot)) -> SweepLoomApp {
    let mut app = for_layout_tests();
    let inner = sweeploom_disks::fake::FakeBackend::new();
    app.disks.data = Data::with_backend(Box::new(Tweaked { inner, edit }));
    app
}

/// An app with the fake machine and a finished fake scan of C:.
fn scanned_app() -> SweepLoomApp {
    let mut app = for_layout_tests();
    app.inventory = sweeploom_disks::fake_tree::report('C');
    app.inventory_at = Some(crate::scan_history::now_ms());
    app
}

/// Draw the screen as the chrome does, at `size`, and report what the page measured.
fn measure(app: &mut SweepLoomApp, size: Vec2) -> PageFit {
    let ctx = Context::default();
    crate::theme::apply(&ctx, ThemeMode::Dark, 1.0);
    for _ in 0..3 {
        let input = RawInput {
            screen_rect: Some(Rect::from_min_size(Pos2::ZERO, size)),
            ..RawInput::default()
        };
        let _ = ctx.run(input, |ctx| {
            egui::CentralPanel::default()
                .frame(Frame::NONE)
                .show(ctx, |ui| {
                    fit::page(ui, |ui| crate::disks::ui(app, ui));
                });
        });
    }
    fit::last(&ctx).unwrap_or_default()
}

fn frame(
    ctx: &Context,
    app: &mut SweepLoomApp,
    size: Vec2,
    events: Vec<Event>,
) -> egui::FullOutput {
    let input = RawInput {
        screen_rect: Some(Rect::from_min_size(Pos2::ZERO, size)),
        events,
        ..RawInput::default()
    };
    ctx.run(input, |ctx| {
        egui::CentralPanel::default()
            .frame(Frame::NONE)
            .show(ctx, |ui| {
                fit::page(ui, |ui| crate::disks::ui(app, ui));
            });
    })
}

fn collect_text(shape: &Shape, out: &mut String) {
    match shape {
        Shape::Text(text) => {
            out.push_str(text.galley.text());
            out.push('\n');
        }
        Shape::Vec(shapes) => shapes.iter().for_each(|shape| collect_text(shape, out)),
        _ => {}
    }
}

fn texts(output: &egui::FullOutput) -> String {
    let mut out = String::new();
    for clipped in &output.shapes {
        collect_text(&clipped.shape, &mut out);
    }
    out
}

fn find_text(output: &egui::FullOutput, want: &str) -> Option<Rect> {
    fn walk(shape: &Shape, want: &str) -> Option<Rect> {
        match shape {
            Shape::Text(text) if text.galley.text().starts_with(want) => {
                Some(Rect::from_min_size(text.pos, text.galley.size()))
            }
            Shape::Vec(shapes) => shapes.iter().find_map(|shape| walk(shape, want)),
            _ => None,
        }
    }
    output
        .shapes
        .iter()
        .find_map(|clipped| walk(&clipped.shape, want))
}

fn pointer_click(
    ctx: &Context,
    app: &mut SweepLoomApp,
    at: Pos2,
    button: PointerButton,
) -> egui::FullOutput {
    let size = vec2(1100.0, 772.0);
    let event = |pressed| Event::PointerButton {
        pos: at,
        button,
        pressed,
        modifiers: Modifiers::NONE,
    };
    frame(ctx, app, size, vec![Event::PointerMoved(at)]);
    frame(ctx, app, size, vec![event(true)]);
    frame(ctx, app, size, vec![event(false)])
}

fn check(app: &mut SweepLoomApp, view: DisksView, size: Vec2, tier: Tier) -> Option<String> {
    app.disks.view = view;
    let fit = measure(app, size);
    let at = format!("{view:?} at {}x{}", size.x, size.y);
    if fit.fallback || fit.overflow > 1.0 {
        return Some(format!(
            "{at}: overflow {:.1}, fallback {}",
            fit.overflow, fit.fallback
        ));
    }
    if fit.tier != tier {
        return Some(format!("{at}: tier {:?}, wanted {tier:?}", fit.tier));
    }
    if !fit.trailing || fit.trailing_height < TABLE_MIN + TABLE_HEAD {
        return Some(format!(
            "{at}: trailing {} ({:.0})",
            fit.trailing, fit.trailing_height
        ));
    }
    None
}

fn all_fit(app: &mut SweepLoomApp) {
    let mut bad = Vec::new();
    for (size, tier) in SIZES {
        for view in VIEWS {
            bad.extend(check(app, view, size, tier));
        }
    }
    assert!(bad.is_empty(), "{}", bad.join("\n"));
}

#[test]
fn every_tab_fits_at_three_sizes_with_fake_data_and_a_scan() {
    all_fit(&mut scanned_app());
}

#[test]
fn every_tab_fits_without_a_scan() {
    all_fit(&mut for_layout_tests());
}

#[test]
fn the_layout_tab_fits_on_the_data_volume_with_a_bitmap() {
    let mut app = scanned_app();
    app.disks.volume = Some(d_id());
    for (size, tier) in SIZES {
        assert_eq!(check(&mut app, DisksView::Layout, size, tier), None);
    }
    app.disks.volume = Some(c_id());
    for (size, tier) in SIZES {
        assert_eq!(check(&mut app, DisksView::Layout, size, tier), None);
    }
}

#[test]
fn an_empty_snapshot_draws_every_tab_without_a_panic() {
    let mut app = app_with(|snapshot| snapshot.disks.clear());
    for (size, _) in SIZES {
        for view in VIEWS {
            app.disks.view = view;
            let fit = measure(&mut app, size);
            assert!(fit.overflow <= 1.0, "{view:?} {size:?}");
        }
    }
}

#[test]
fn a_disk_with_an_unreadable_table_is_a_line_in_its_card_not_a_dialog() {
    let mut app = app_with(|snapshot| {
        snapshot.disks[1].partitions.clear();
        snapshot.disks[1].free.clear();
        snapshot.disks[1].error = Some("Access denied".to_owned());
    });
    for (size, tier) in SIZES {
        assert_eq!(check(&mut app, DisksView::Drives, size, tier), None);
        assert_eq!(check(&mut app, DisksView::Health, size, tier), None);
    }
    assert!(!crate::disks::dialog_open(&app));
}

#[test]
fn the_store_look_fits_too() {
    let mut app = scanned_app();
    app.disks.ui.force_store = true;
    all_fit(&mut app);
}

#[test]
fn a_selected_free_area_and_a_selected_disk_fit() {
    let mut app = for_layout_tests();
    let snapshot = app.disks.data.snapshot().unwrap().clone();
    let disk = &snapshot.disks[1];
    let extent = disk.free[0];
    let picks = [
        Selection::Free {
            disk: disk.id.clone(),
            extent,
        },
        Selection::Disk(disk.id.clone()),
        Selection::Partition {
            disk: disk.id.clone(),
            extent: disk.partitions[0].extent,
        },
    ];
    for pick in picks {
        app.disks.selection = Some(pick);
        for (size, tier) in SIZES {
            assert_eq!(check(&mut app, DisksView::Drives, size, tier), None);
        }
    }
}

#[test]
fn the_default_selection_is_the_windows_volume_and_is_never_stored() {
    let app = for_layout_tests();
    let snapshot = app.disks.data.snapshot().unwrap();
    let Some(Selection::Partition { disk, extent }) =
        crate::disks::drives::first_selection(snapshot)
    else {
        panic!("no default selection");
    };
    let part = snapshot.disks[0]
        .partitions
        .iter()
        .find(|p| p.extent == extent)
        .unwrap();
    assert_eq!(disk.number, 0);
    assert_eq!(part.volume.as_ref().unwrap().letters, ['C']);
    let mut app = app;
    let _ = measure(&mut app, vec2(1100.0, 772.0));
    assert!(app.disks.selection.is_none());
}

#[test]
fn a_gone_selection_is_dropped_and_the_default_is_drawn() {
    let mut app = for_layout_tests();
    app.disks.selection = Some(Selection::Disk(DiskId {
        number: 9,
        unique: "gone".into(),
    }));
    let _ = measure(&mut app, vec2(1100.0, 772.0));
    assert!(app.disks.selection.is_none());
}
#[test]
fn arrow_keys_move_along_a_disk_and_across_disks() {
    let app = for_layout_tests();
    let snapshot = app.disks.data.snapshot().unwrap();
    let (d0, d1) = (&snapshot.disks[0], &snapshot.disks[1]);
    let at = |disk: &sweeploom_disks::Disk, index: usize| Selection::Partition {
        disk: disk.id.clone(),
        extent: disk.partitions[index].extent,
    };
    let step = crate::disks::drives::step;
    assert_eq!(step(snapshot, &at(d0, 0), 1, 0), at(d0, 1));
    assert_eq!(step(snapshot, &at(d0, 0), -1, 0), at(d0, 0));
    assert_eq!(step(snapshot, &at(d0, 2), 0, 1), at(d1, 2));
    assert_eq!(step(snapshot, &at(d1, 1), 0, -1), at(d0, 1));
    let last = at(d0, d0.partitions.len() - 1);
    assert_eq!(step(snapshot, &last, 1, 0), last);
    let whole = Selection::Disk(d0.id.clone());
    assert_eq!(step(snapshot, &whole, 1, 0), whole);
}

#[test]
fn every_action_is_listed_and_blocked_exactly_when_the_safety_table_says_no() {
    let app = for_layout_tests();
    let snapshot = app.disks.data.snapshot().unwrap();
    let disk = &snapshot.disks[0];
    let part = disk
        .partitions
        .iter()
        .find(|p| p.volume.as_ref().is_some_and(|v| v.flags.boot))
        .unwrap();
    let spot = Spot::Partition(disk, part);
    let list = crate::disks::drives::actions_for(&spot);
    let labels: Vec<&str> = list.iter().map(|a| a.label).collect();
    assert_eq!(labels.len(), 6, "{labels:?}");
    for item in list {
        let why = crate::disks::drives::blocked(&app, disk, item.classes, &spot);
        let all_no = item.classes.iter().all(|&class| {
            matches!(
                sweeploom_disks::safety::allowed(class, &spot, &snapshot.host, None),
                sweeploom_disks::Allow::No(_)
            )
        });
        assert_eq!(why.is_some(), all_no, "{}", item.label);
    }
    let free = Spot::Free(&snapshot.disks[1], snapshot.disks[1].free[0]);
    assert_eq!(crate::disks::drives::actions_for(&free).len(), 1);
    let whole = crate::disks::drives::actions_for(&Spot::Disk(disk));
    assert_eq!(whole.len(), 1);
    assert_eq!(whole[0].label, "Clone disk…");
    let _ = OpClass::Delete;
}

#[test]
fn a_selected_whole_disk_shows_the_clone_action() {
    let mut app = for_layout_tests();
    let disk = app.disks.data.snapshot().unwrap().disks[1].id.clone();
    app.disks.selection = Some(Selection::Disk(disk));
    let ctx = Context::default();
    crate::theme::apply(&ctx, ThemeMode::Dark, 1.0);
    let output = frame(&ctx, &mut app, vec2(1100.0, 772.0), Vec::new());
    let text = texts(&output);
    assert!(text.contains("Clone disk…"), "missing clone action: {text}");
}

#[test]
fn clicking_a_card_icon_selects_the_whole_disk() {
    let mut app = for_layout_tests();
    let disk = app.disks.data.snapshot().unwrap().disks[1].id.clone();
    let ctx = Context::default();
    crate::theme::apply(&ctx, ThemeMode::Dark, 1.0);
    let output = frame(&ctx, &mut app, vec2(1100.0, 772.0), Vec::new());
    let title = find_text(&output, "Disk 1 ·").expect("disk title");
    let icon = Pos2::new(title.left() - 18.0, title.center().y);
    pointer_click(&ctx, &mut app, icon, PointerButton::Primary);
    assert_eq!(app.disks.selection, Some(Selection::Disk(disk)));
}

#[test]
fn right_clicking_a_disk_title_selects_it_and_offers_clone() {
    let mut app = for_layout_tests();
    let disk = app.disks.data.snapshot().unwrap().disks[1].id.clone();
    let ctx = Context::default();
    crate::theme::apply(&ctx, ThemeMode::Dark, 1.0);
    let output = frame(&ctx, &mut app, vec2(1100.0, 772.0), Vec::new());
    let title = find_text(&output, "Disk 1 ·").expect("disk title");
    pointer_click(&ctx, &mut app, title.center(), PointerButton::Secondary);
    assert_eq!(app.disks.selection, Some(Selection::Disk(disk)));
    let output = frame(&ctx, &mut app, vec2(1100.0, 772.0), Vec::new());
    let text = texts(&output);
    assert_eq!(
        text.matches("Clone disk…").count(),
        2,
        "clone must be in both the detail card and the open context menu: {text}"
    );
}

#[test]
fn right_clicking_a_partition_selects_it_before_showing_its_menu() {
    let mut app = for_layout_tests();
    let snapshot = app.disks.data.snapshot().unwrap().clone();
    let disk = &snapshot.disks[1];
    let part = disk
        .partitions
        .iter()
        .find(|part| {
            part.volume
                .as_ref()
                .is_some_and(|volume| volume.letters == ['D'])
        })
        .expect("D partition");
    let wanted = Selection::Partition {
        disk: disk.id.clone(),
        extent: part.extent,
    };
    let ctx = Context::default();
    crate::theme::apply(&ctx, ThemeMode::Dark, 1.0);
    let output = frame(&ctx, &mut app, vec2(1100.0, 772.0), Vec::new());
    let title = find_text(&output, "D:").expect("partition label");
    pointer_click(&ctx, &mut app, title.center(), PointerButton::Secondary);
    assert_eq!(app.disks.selection, Some(wanted));
}
