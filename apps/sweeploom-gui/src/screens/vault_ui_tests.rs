//! UI behaviour of the Vault on the fake vault (I.1 GUI #4, #15, #16): the Undo toast, the keys of
//! the Items tab and the shortcuts an unsaved form blocks. Frames are real egui runs with injected input.

use std::time::{Duration, Instant};

use eframe::egui::{self, Event, Key, Modifiers, Pos2, Rect, vec2};

use super::items::search_id;
use super::jobs::Job;
use super::state::VaultFake;
use crate::app::SweepLoomApp;
use crate::nav::Nav;
use crate::top_tabs::VaultView;

struct Rig {
    ctx: egui::Context,
    app: SweepLoomApp,
}

fn key(key: Key, modifiers: Modifiers) -> Event {
    Event::Key {
        key,
        physical_key: Some(key),
        pressed: true,
        repeat: false,
        modifiers,
    }
}

impl Rig {
    fn new(fake: VaultFake) -> Self {
        let mut app = crate::app::for_layout_tests();
        app.nav = Nav::Vault;
        app.vault.inject_fake(fake);
        let ctx = egui::Context::default();
        crate::theme::apply(&ctx, crate::prefs::ThemeMode::Dark, 1.0);
        let mut rig = Self { ctx, app };
        rig.frames(Vec::new());
        rig
    }

    /// Run three frames; the events arrive in the first.
    fn frames(&mut self, events: Vec<Event>) {
        let size = vec2(880.0, 600.0);
        for n in 0..3 {
            let input = egui::RawInput {
                screen_rect: Some(Rect::from_min_size(Pos2::ZERO, size)),
                events: if n == 0 { events.clone() } else { Vec::new() },
                ..egui::RawInput::default()
            };
            let _ = self
                .ctx
                .run(input, |ctx| crate::chrome::draw(ctx, &mut self.app));
        }
    }

    /// Let the worker thread finish what is queued, applying each result.
    fn settle(&mut self) {
        for _ in 0..400 {
            self.app.vault.poll(&self.ctx);
            if !self.app.vault.busy() {
                return;
            }
            std::thread::sleep(Duration::from_millis(5));
        }
        panic!("the vault worker did not finish");
    }

    fn trashed(&self, name: &str) -> bool {
        (self.app.vault.data.summaries.iter())
            .find(|item| item.name == name)
            .is_some_and(|item| item.trashed)
    }
}

#[test]
fn undo_puts_the_item_back_and_a_toast_that_runs_out_leaves_it_trashed() {
    let mut rig = Rig::new(VaultFake::Unlocked);
    let ctx = rig.ctx.clone();
    let job = Job::Trash {
        name: "openai-api".to_owned(),
        title: "OpenAI API".to_owned(),
    };
    rig.app.vault.run(&ctx, job);
    rig.settle();
    assert!(rig.trashed("openai-api"));
    let toast = rig.app.vault.toasts.current().cloned().expect("the toast");
    assert!(toast.text.contains("OpenAI API"));
    // Undo is what the toast hands back; the screen runs the restore job for it.
    let restore = Job::Restore {
        name: "openai-api".to_owned(),
    };
    rig.app.vault.run(&ctx, restore);
    rig.settle();
    assert!(!rig.trashed("openai-api"));

    let job = Job::Trash {
        name: "home-wifi".to_owned(),
        title: "Home Wi-Fi".to_owned(),
    };
    rig.app.vault.run(&ctx, job);
    rig.settle();
    let later = Instant::now() + Duration::from_secs(9);
    assert!(rig.app.vault.toasts.expire(later));
    assert!(rig.app.vault.toasts.current().is_none());
    assert!(rig.trashed("home-wifi"));
}

#[test]
fn the_search_box_keeps_focus_while_up_down_enter_and_escape_drive_the_list() {
    let mut rig = Rig::new(VaultFake::Unlocked);
    let first = rig.app.vault.data.selected.clone();
    rig.ctx.memory_mut(|mem| mem.request_focus(search_id()));
    rig.frames(Vec::new());
    assert!(rig.ctx.memory(|mem| mem.has_focus(search_id())));
    rig.frames(vec![key(Key::ArrowDown, Modifiers::NONE)]);
    let second = rig.app.vault.data.selected.clone();
    assert!(
        second.is_some() && second != first,
        "{first:?} -> {second:?}"
    );
    assert!(rig.ctx.memory(|mem| mem.has_focus(search_id())));
    rig.frames(vec![key(Key::ArrowUp, Modifiers::NONE)]);
    assert_eq!(rig.app.vault.data.selected, first);
    rig.frames(vec![key(Key::Enter, Modifiers::NONE)]);
    assert!(rig.app.vault.edit.is_some(), "Enter opens the item");
    rig.app.vault.edit = None;
    rig.app.vault.view.query = "git".to_owned();
    rig.ctx.memory_mut(|mem| mem.request_focus(search_id()));
    rig.frames(Vec::new());
    rig.frames(vec![key(Key::Escape, Modifiers::NONE)]);
    assert!(rig.app.vault.view.query.is_empty());
    assert!(rig.ctx.memory(|mem| mem.has_focus(search_id())));
    rig.frames(vec![key(Key::Escape, Modifiers::NONE)]);
    assert!(!rig.ctx.memory(|mem| mem.has_focus(search_id())));
}

#[test]
fn an_unsaved_form_blocks_the_tab_shortcuts() {
    let jump = || key(Key::Num2, Modifiers::COMMAND);
    let mut rig = Rig::new(VaultFake::Unlocked);
    rig.frames(vec![jump()]);
    assert_eq!(
        rig.app.vault_view,
        VaultView::Sync,
        "Ctrl+2 jumps when free"
    );
    rig.app.vault_view = VaultView::Items;
    rig.app.vault.select(Some("github-work".to_owned()));
    let summary = rig.app.vault.selected_summary().cloned().unwrap();
    let mut form = super::edit::Form::of(&summary);
    form.touched = true;
    rig.app.vault.edit = Some(form);
    assert!(rig.app.vault.blocks_shortcuts());
    rig.frames(vec![jump(), key(Key::Tab, Modifiers::COMMAND)]);
    assert_eq!(rig.app.vault_view, VaultView::Items);
    assert_eq!(rig.app.nav, Nav::Vault);
}
