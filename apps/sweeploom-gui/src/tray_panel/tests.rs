//! Tests of the tray panel (I.1 #10): the Go-to list, the layout budget, the tiles, the keyboard,
//! focus loss and the re-open guard. Headless: no window, no tray, no OS call.

use std::time::Duration;

use eframe::egui::{self, RawInput, Rect, Shape, Vec2};

use super::actions::Action;
use super::model::{MAX_H, METER_H, PanelInput, nav_list};
use super::paint::CLIP_KEY;
use super::rows;
use crate::drives::{DriveId, DriveRow, RowState};
use crate::nav::Nav;
use crate::prefs::ThemeMode;
use crate::screens::VaultStatus;

/// A connected drive, idle.
pub(super) fn drive(id: &str, name: &str, armed: bool) -> DriveRow {
    DriveRow {
        id: DriveId(id.to_owned()),
        name: name.to_owned(),
        letter: Some('E'),
        present: true,
        sure: true,
        state: RowState::Idle { last: None },
        armed,
        attention: false,
        ask: None,
    }
}

pub(super) fn input(vault: VaultStatus, drives: Vec<DriveRow>, meter: bool) -> PanelInput {
    PanelInput {
        live: true,
        meter_line: meter.then(|| "CPU 12% · RAM 9.4 GB · Watch: 2 new".to_owned()),
        hidden: false,
        vault,
        fill: true,
        fill_key: "Ctrl+Alt+P".into(),
        sync: true,
        drives,
        nav: nav_list(),
    }
}

pub(super) fn two_drives() -> Vec<DriveRow> {
    let mut backup = drive("d-1", "Backup-64", false);
    backup.state = RowState::Running { pct: 42 };
    vec![backup, drive("d-2", "KEY", true)]
}

pub(super) fn unlocked() -> VaultStatus {
    VaultStatus::Unlocked {
        locks_in: Some(Duration::from_secs(28 * 60)),
    }
}

pub(super) fn themed() -> egui::Context {
    let ctx = egui::Context::default();
    crate::theme::apply(&ctx, ThemeMode::Dark, 1.0);
    // Fonts are installed at the start of the next pass.
    let _ = ctx.run(RawInput::default(), |_| {});
    ctx
}

pub(super) fn screen(height: f32) -> RawInput {
    RawInput {
        screen_rect: Some(Rect::from_min_size(
            egui::Pos2::ZERO,
            Vec2::new(340.0, height),
        )),
        ..RawInput::default()
    }
}

/// Every string drawn in a pass.
fn texts(shapes: &[egui::epaint::ClippedShape]) -> Vec<String> {
    fn walk(shape: &Shape, out: &mut Vec<String>) {
        match shape {
            Shape::Text(text) => out.push(text.galley.text().to_owned()),
            Shape::Vec(items) => items.iter().for_each(|item| walk(item, out)),
            _ => {}
        }
    }
    let mut out = Vec::new();
    shapes
        .iter()
        .for_each(|clipped| walk(&clipped.shape, &mut out));
    out
}

/// Lay the panel out once; returns the painted height, the strings and the number of cut labels.
fn layout(input: &PanelInput) -> (f32, Vec<String>, u32) {
    let ctx = themed();
    ctx.data_mut(|data| data.remove::<u32>(egui::Id::new(CLIP_KEY)));
    let mut height = 0.0;
    let output = ctx.run(screen(600.0), |ctx| {
        egui::CentralPanel::default()
            .frame(egui::Frame::NONE)
            .show(ctx, |ui| {
                let top = ui.cursor().top();
                let _ = rows::draw(ui, input, None);
                height = ui.cursor().top() - top;
            });
    });
    let cut = ctx.data(|data| data.get_temp::<u32>(egui::Id::new(CLIP_KEY)).unwrap_or(0));
    (height, texts(&output.shapes), cut)
}

#[test]
fn the_go_to_list_is_the_sidebar_list() {
    let app = crate::app::for_tests();
    let panel = PanelInput::of(&app);
    let want: Vec<Nav> = Nav::ALL.into_iter().filter(|nav| nav.visible()).collect();
    assert_eq!(panel.nav, want);
    assert_eq!(panel.nav.contains(&Nav::Browser), !crate::edition::STORE);
    assert_eq!(
        panel.nav.len(),
        Nav::ALL.len() - usize::from(crate::edition::STORE)
    );
}

#[test]
fn ten_entries_two_drives_and_the_meter_line_fit_without_cut_labels() {
    let with = input(unlocked(), two_drives(), true);
    let (height, strings, cut) = layout(&with);
    assert_eq!(cut, 0, "labels were cut: {strings:?}");
    assert!(height <= MAX_H, "{height}");
    assert!((height - with.content_height()).abs() < 0.5, "{height}");
    assert!((with.content_height() - 444.0).abs() < 0.01);
    let without = input(unlocked(), two_drives(), false);
    let (shorter, _, cut) = layout(&without);
    assert_eq!(cut, 0);
    assert!((height - shorter - METER_H).abs() < 0.5);
}

#[test]
fn a_label_too_long_for_its_column_is_cut_and_counted() {
    let mut long = two_drives();
    long[1].name = "A drive with a very long volume label".to_owned();
    let (_, shown, cut) = layout(&input(unlocked(), long, false));
    assert!(cut >= 1, "the cut label was not counted");
    assert!(shown.iter().any(|text| text.ends_with('…')));
}

#[test]
fn the_panel_shows_the_words_of_each_state_and_never_mac_words() {
    let (_, shown, _) = layout(&input(unlocked(), two_drives(), true));
    let all = shown.join(" | ");
    for word in [
        "SweepLoom",
        "Live",
        "Quick Fill",
        "Lock vault",
        "Sync now",
        "Vault",
        "Unlocked · locks in 28 min",
        "Backup-64",
        "Syncing 42%",
        "KEY",
        "GO TO",
        "Quit SweepLoom",
    ] {
        assert!(all.contains(word), "{word} missing in {all}");
    }
    assert!(!all.contains("this Mac") && !all.contains("Finder"));
    let (_, locked, _) = layout(&input(VaultStatus::Locked, Vec::new(), false));
    let all = locked.join(" | ");
    assert!(all.contains("Unlock vault") && all.contains("Locked"));
    assert!(!all.contains("Lock vault"));
}

#[test]
fn a_thirteenth_nav_entry_still_fits_and_the_layout_has_a_hard_limit() {
    let mut many = input(unlocked(), two_drives(), true);
    many.nav = (0..13)
        .map(|index| Nav::ALL[index % Nav::ALL.len()])
        .collect();
    assert!(many.content_height() <= MAX_H, "{}", many.content_height());
    // Past 15 entries the chips need a sixth row: this layout fits the current list.
    many.nav = (0..16)
        .map(|index| Nav::ALL[index % Nav::ALL.len()])
        .collect();
    assert!(many.content_height() > MAX_H);
    assert!(nav_list().len() <= 15, "the panel needs a new layout");
}

#[test]
fn the_tiles_follow_the_vault_and_the_drives() {
    let tiles = |vault, drives| input(vault, drives, false).tiles();
    let locked = tiles(VaultStatus::Locked, Vec::new());
    assert_eq!(
        locked.iter().map(|tile| tile.label).collect::<Vec<_>>(),
        ["Quick Fill", "Unlock vault", "Sync now"]
    );
    assert!(!locked[2].enabled);
    assert_eq!(tiles(unlocked(), Vec::new())[1].label, "Lock vault");
    assert_eq!(
        tiles(VaultStatus::NoVault, Vec::new())[1].label,
        "Set up vault"
    );
    assert!(tiles(unlocked(), two_drives())[2].enabled);
    let mut store = input(unlocked(), Vec::new(), false);
    store.fill = false;
    store.sync = false;
    assert_eq!(store.tiles().len(), 1);
}

#[test]
fn more_than_two_drives_add_a_count_to_the_second_row() {
    let mut three = two_drives();
    three.push(drive("d-3", "Third", false));
    let panel = input(unlocked(), three, false);
    assert_eq!(panel.shown_drives().len(), 2);
    assert_eq!(panel.more_drives(), 1);
    let (_, shown, cut) = layout(&panel);
    assert_eq!(cut, 0);
    assert!(shown.iter().any(|text| text.contains("+1 more")));
}

#[test]
fn the_focus_order_is_tiles_rows_chips_then_the_footer() {
    let items = input(unlocked(), two_drives(), false).focus_items();
    assert_eq!(items[0], Action::QuickFill);
    assert_eq!(items[1], Action::LockToggle);
    assert_eq!(items[2], Action::SyncAll);
    assert_eq!(items[3], Action::OpenVault);
    assert_eq!(items[4], Action::OpenSync(DriveId("d-1".into())));
    assert_eq!(items[6], Action::Go(Nav::Overview));
    assert_eq!(items[items.len() - 2], Action::ToggleWindow);
    assert_eq!(items[items.len() - 1], Action::Quit);
    let none = input(VaultStatus::Locked, Vec::new(), false).focus_items();
    assert!(
        !none.contains(&Action::SyncAll),
        "a disabled tile is skipped"
    );
}
