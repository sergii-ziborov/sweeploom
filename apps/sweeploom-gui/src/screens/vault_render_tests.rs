//! Headless renders of the Vault (I.1 GUI #1, #2, #5): every state fits 620 x 512 and 1114 x 770
//! without a page scroll, the lists keep their minimum rows, a secret is drawn only while it is
//! revealed, and no unavailable method or other OS's word shows. Text is read back from the shapes.

use std::time::Instant;

use eframe::egui::{self, Pos2, Rect, Shape, vec2};
use zeroize::Zeroizing;

use super::state::VaultFake;
use crate::app::SweepLoomApp;
use crate::nav::Nav;
use crate::top_tabs::SettingsView;
use crate::widgets::fit;

const SMALL: egui::Vec2 = vec2(620.0, 512.0);
const WIDE: egui::Vec2 = vec2(1114.0, 770.0);

struct Rig {
    ctx: egui::Context,
    app: SweepLoomApp,
}

fn collect(shape: &Shape, out: &mut String) {
    match shape {
        Shape::Text(text) => {
            out.push_str(text.galley.text());
            out.push('\n');
        }
        Shape::Vec(shapes) => shapes.iter().for_each(|shape| collect(shape, out)),
        _ => {}
    }
}

impl Rig {
    fn new(fake: VaultFake) -> Self {
        let mut app = crate::app::for_layout_tests();
        app.nav = Nav::Vault;
        app.vault.inject_fake(fake);
        let ctx = egui::Context::default();
        crate::theme::apply(&ctx, crate::prefs::ThemeMode::Dark, 1.0);
        Self { ctx, app }
    }

    /// Draw the window for a content area; return the page fit and every string drawn.
    fn draw(&mut self, content: egui::Vec2) -> (fit::PageFit, String) {
        let window = content + vec2(260.0, 88.0);
        let mut text = String::new();
        for _ in 0..3 {
            let input = egui::RawInput {
                screen_rect: Some(Rect::from_min_size(Pos2::ZERO, window)),
                ..egui::RawInput::default()
            };
            let output = self
                .ctx
                .run(input, |ctx| crate::chrome::draw(ctx, &mut self.app));
            text.clear();
            for clipped in &output.shapes {
                collect(&clipped.shape, &mut text);
            }
        }
        (fit::last(&self.ctx).unwrap_or_default(), text)
    }

    fn metric(&self, key: &str) -> f32 {
        self.ctx
            .data(|data| data.get_temp::<f32>(egui::Id::new(key)))
            .unwrap_or(0.0)
    }
}

const STATES: [VaultFake; 7] = [
    VaultFake::NoVault,
    VaultFake::Locked,
    VaultFake::Unlocked,
    VaultFake::Empty,
    VaultFake::FileMissing,
    VaultFake::Missing,
    VaultFake::Damaged,
];

#[test]
fn every_state_fits_the_smallest_and_a_wide_window_without_a_page_scroll() {
    for fake in STATES {
        for content in [SMALL, WIDE] {
            let mut rig = Rig::new(fake);
            let (page, _) = rig.draw(content);
            let at = format!("{fake:?} at {}x{}: {page:?}", content.x, content.y);
            assert!(!page.fallback && page.overflow <= 1.0, "{at}");
        }
    }
}

#[test]
fn the_unlocked_lists_keep_their_minimum_rows() {
    for content in [SMALL, WIDE] {
        let mut rig = Rig::new(VaultFake::Unlocked);
        rig.app.vault.select(Some("github-work".to_owned()));
        let (page, _) = rig.draw(content);
        assert!(page.trailing && page.trailing_height >= fit::TABLE_MIN + fit::TABLE_HEAD);
        assert!(
            rig.metric("vault.list") >= 8.0 * 48.0,
            "list {}",
            rig.metric("vault.list")
        );
        assert!(
            rig.metric("vault.fields") >= 4.0 * 44.0,
            "fields {}",
            rig.metric("vault.fields")
        );
    }
}

#[test]
fn the_edit_form_fits_at_the_smallest_size_with_its_buttons_pinned() {
    let mut rig = Rig::new(VaultFake::Unlocked);
    rig.app.vault.select(Some("github-work".to_owned()));
    let summary = rig.app.vault.selected_summary().cloned().unwrap();
    rig.app.vault.edit = Some(super::edit::Form::of(&summary));
    let (page, text) = rig.draw(SMALL);
    assert!(!page.fallback && page.overflow <= 1.0, "{page:?}");
    assert!(text.contains("Save") && text.contains("Cancel"));
    assert!(
        rig.metric("vault.edit.list") >= 4.0 * 52.0,
        "edit list {}",
        rig.metric("vault.edit.list")
    );
}

#[test]
fn a_password_is_drawn_only_while_it_is_revealed() {
    let secret = "admin123";
    let mut rig = Rig::new(VaultFake::Unlocked);
    rig.app.vault.select(Some("router-admin".to_owned()));
    let (_, hidden) = rig.draw(SMALL);
    assert!(hidden.contains("Router admin") && !hidden.contains(secret));
    let now = Instant::now();
    let show = |rig: &mut Rig, name: &str| {
        let value = Zeroizing::new(secret.to_owned());
        rig.app
            .vault
            .reveal
            .show((name, "password"), value, 20, now);
    };
    show(&mut rig, "router-admin");
    assert!(rig.draw(SMALL).1.contains(secret));
    // Time up, a new selection and a lock each hide it again.
    rig.app
        .vault
        .reveal
        .expire(now + std::time::Duration::from_secs(21));
    assert!(!rig.draw(SMALL).1.contains(secret));
    show(&mut rig, "router-admin");
    rig.app.vault.select(Some("github-work".to_owned()));
    assert!(!rig.draw(SMALL).1.contains(secret));
    show(&mut rig, "github-work");
    rig.app.vault.lock_now(super::state::LockReason::User);
    assert!(!rig.draw(SMALL).1.contains(secret));
}

#[test]
fn every_state_speaks_only_of_this_os() {
    let other = if cfg!(target_os = "macos") {
        "Windows"
    } else {
        "this Mac"
    };
    for fake in STATES {
        let mut rig = Rig::new(fake);
        let (_, text) = rig.draw(SMALL);
        assert!(
            !text.contains(other) && !text.contains("only available on macOS"),
            "{fake:?}"
        );
        if !cfg!(target_os = "macos") {
            assert!(!text.contains("Finder"), "{fake:?}");
        }
    }
}

#[cfg(windows)]
#[test]
fn windows_hello_is_drawn_only_when_it_works_and_this_pc_has_a_slot() {
    let mut rig = Rig::new(VaultFake::Locked);
    assert!(rig.draw(SMALL).1.contains("Unlock with Windows Hello"));
    rig.app.vault.hello.supported = Some(false);
    assert!(!rig.draw(SMALL).1.contains("Windows Hello"));
    rig.app.vault.hello.supported = Some(true);
    rig.app.vault.hello.slot = false;
    assert!(!rig.draw(SMALL).1.contains("Unlock with Windows Hello"));
}

#[test]
fn the_empty_states_say_what_is_missing() {
    let mut rig = Rig::new(VaultFake::Unlocked);
    rig.app.vault.view.query = "zzz-nothing".to_owned();
    assert!(rig.draw(SMALL).1.contains("No items match"));
    rig.app.vault.view.query.clear();
    rig.app.vault.view.filter = super::view::Filter::Trash;
    rig.app.vault.data.summaries.retain(|item| !item.trashed);
    assert!(rig.draw(SMALL).1.contains("Trash is empty"));
    rig.app.vault.view.filter = super::view::Filter::Attention;
    for item in &mut rig.app.vault.data.summaries {
        item.health = Default::default();
    }
    assert!(rig.draw(SMALL).1.contains("Nothing needs attention"));
    assert!(
        Rig::new(VaultFake::Empty)
            .draw(SMALL)
            .1
            .contains("Your vault is empty")
    );
}

#[test]
fn a_damaged_vault_can_be_checked_again_or_replaced_with_another_folder() {
    let (_, text) = Rig::new(VaultFake::Damaged).draw(SMALL);
    assert!(text.contains("Check again"), "{text}");
    assert!(text.contains("Use another"), "{text}");
}

#[test]
fn banners_take_one_row_and_the_rest_wait_behind_a_chip() {
    let mut rig = Rig::new(VaultFake::Unlocked);
    rig.app.vault.banners.changed = true;
    rig.app.vault.banners.migrated = Some(std::path::PathBuf::from("vault.slv.v1-backup.json"));
    rig.app.vault.banners.import_done = Some(214);
    let (page, text) = rig.draw(SMALL);
    assert!(!page.fallback && page.overflow <= 1.0, "{page:?}");
    assert!(text.contains("2 more"));
    assert!(rig.metric("vault.list") >= 8.0 * 48.0);
}

#[test]
fn the_rotation_card_is_a_banner_with_two_answers_until_it_is_answered() {
    let mut rig = Rig::new(VaultFake::Unlocked);
    let (_, text) = rig.draw(SMALL);
    assert!(!text.contains("Rotate vault key"));
    rig.app.offer_key_rotation();
    let (page, text) = rig.draw(SMALL);
    assert!(!page.fallback && page.overflow <= 1.0, "{page:?}");
    assert!(
        text.contains("Rotate vault key") && text.contains("Later"),
        "{text}"
    );
    rig.app.prefs.vault.rotate_offer = crate::prefs::RotateOffer::Done;
    assert!(!rig.draw(SMALL).1.contains("Rotate vault key"));
}

#[test]
fn settings_vault_fits_the_smallest_size() {
    let mut rig = Rig::new(VaultFake::Unlocked);
    rig.app.nav = Nav::Settings;
    rig.app.settings_view = SettingsView::Vault;
    let (page, text) = rig.draw(SMALL);
    assert!(!page.fallback && page.overflow <= 1.0, "{page:?}");
    assert!(text.contains("Locking & unlock") && text.contains("Passwords & screen"));
}
