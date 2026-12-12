//! The toolbar, the filter and new-item menus, and the category rail of the Items tab.

use eframe::egui::{self, Align, Layout, RichText, Sense, TextEdit, vec2};
use sweeploom_vault::Category;

use super::parts::{self, CATEGORIES, category_name, category_plural};
use super::state::{Dialog, VaultScreen, VaultStatus};
use super::view::{Counts, Filter, Sort, View, counts, filter_label, tags};
use crate::app::SweepLoomApp;
use crate::icons::{Glyph, TabGlyph};
use crate::nav::Dest;
use crate::theme;
use crate::top_tabs::SettingsView;
use crate::widgets;

/// What the toolbar's menus asked for.
enum Ask {
    New(Category),
    Import,
    Otpauth,
    Lock,
    Passphrase,
    Settings,
    OpenFolder,
}

fn locks_text(screen: &VaultScreen) -> String {
    match screen.status() {
        VaultStatus::Unlocked {
            locks_in: Some(left),
        } => {
            let minutes = left.as_secs().div_ceil(60);
            format!("Unlocked \u{00b7} {minutes} min")
        }
        _ => "Unlocked".to_owned(),
    }
}

pub(super) fn toolbar(app: &mut SweepLoomApp, ui: &mut egui::Ui) {
    let mut ask = None;
    let tally = counts(&app.vault.data.summaries);
    widgets::row(ui, 36.0, |ui| {
        ui.spacing_mut().item_spacing.x = 6.0;
        let hint = RichText::new("Search vault").color(theme::muted(ui));
        let search = ui.add(
            TextEdit::singleline(&mut app.vault.view.query)
                .id(super::items::search_id())
                .hint_text(hint)
                .desired_width(170.0)
                .margin(egui::Margin::symmetric(8, 5)),
        );
        super::items::remember_search_focus(ui.ctx(), search.has_focus());
        filter_menu(app, ui, &tally);
        ui.menu_button("+ New", |ui| ask = new_menu(ui));
        ui.with_layout(Layout::right_to_left(Align::Center), |ui| {
            let dots = parts::dots_button(ui, "More");
            egui::Popup::menu(&dots).show(|ui| ask = ask.take().or_else(|| more_menu(ui)));
            let lock =
                parts::icon_button(ui, Glyph::Tab(TabGlyph::Lock), "Lock vault (Ctrl+L)", true);
            if lock.clicked() {
                ask = Some(Ask::Lock);
            }
            parts::muted(ui, &locks_text(&app.vault));
        });
    });
    if let Some(ask) = ask {
        act(app, ui.ctx(), ask);
    }
}

fn new_menu(ui: &mut egui::Ui) -> Option<Ask> {
    let mut ask = None;
    for cat in CATEGORIES {
        if ui.button(category_name(cat)).clicked() {
            ask = Some(Ask::New(cat));
        }
    }
    ui.separator();
    if ui
        .button("Import passwords from a file (CSV)\u{2026}")
        .clicked()
    {
        ask = Some(Ask::Import);
    }
    if ui.button("Import otpauth link\u{2026}").clicked() {
        ask = Some(Ask::Otpauth);
    }
    if ask.is_some() {
        ui.close();
    }
    ask
}

fn more_menu(ui: &mut egui::Ui) -> Option<Ask> {
    let mut ask = None;
    if ui.button("Change passphrase\u{2026}").clicked() {
        ask = Some(Ask::Passphrase);
    }
    if ui.button("Vault folder\u{2026}").clicked() {
        ask = Some(Ask::Settings);
    }
    let open = format!("Open vault folder in {}", crate::os_words::file_manager());
    if ui.button(open).clicked() {
        ask = Some(Ask::OpenFolder);
    }
    if ui.button("Settings\u{2026}").clicked() {
        ask = Some(Ask::Settings);
    }
    ask
}

fn act(app: &mut SweepLoomApp, ctx: &egui::Context, ask: Ask) {
    match ask {
        Ask::New(cat) => app.vault.start_new(cat, false),
        Ask::Import => app.vault.import.open_dialog(),
        Ask::Otpauth => app.vault.start_new(Category::Login, true),
        Ask::Lock => app.vault.lock_now(super::state::LockReason::User),
        Ask::Passphrase => app.vault.dialog = Some(Dialog::Passphrase),
        Ask::Settings => app.go(Dest::SettingsView(SettingsView::Vault)),
        Ask::OpenFolder => parts::open_folder(std::path::Path::new(app.vault.folder.trim())),
    }
    ctx.request_repaint();
}

fn filter_menu(app: &mut SweepLoomApp, ui: &mut egui::Ui, tally: &Counts) {
    let tags = tags(&app.vault.data.summaries);
    let view = &mut app.vault.view;
    let current = filter_label(&view.filter, tally);
    egui::ComboBox::from_id_salt("vault.filter")
        .selected_text(current)
        .width(130.0)
        .show_ui(ui, |ui| {
            let mut pick = |ui: &mut egui::Ui, filter: Filter, label: String| {
                ui.selectable_value(&mut view.filter, filter, label);
            };
            pick(ui, Filter::All, format!("All items ({})", tally.all));
            pick(
                ui,
                Filter::Favorites,
                format!("Favorites ({})", tally.favorites),
            );
            for (slot, cat) in CATEGORIES.iter().enumerate() {
                let label = format!("{} ({})", category_plural(*cat), tally.per[slot]);
                pick(ui, Filter::Category(*cat), label);
            }
            ui.separator();
            pick(
                ui,
                Filter::Attention,
                format!("Needs attention ({})", tally.attention),
            );
            pick(ui, Filter::Trash, format!("Trash ({})", tally.trash));
            for tag in tags {
                pick(ui, Filter::Tag(tag.clone()), format!("Tag: {tag}"));
            }
            ui.separator();
            for (sort, label) in [
                (Sort::Title, "Sort: Title A-Z"),
                (Sort::Modified, "Sort: Recently modified"),
                (Sort::Used, "Sort: Recently used"),
            ] {
                ui.selectable_value(&mut view.sort, sort, label);
            }
        });
}

pub(super) fn column(ui: &mut egui::Ui, size: egui::Vec2, add: impl FnOnce(&mut egui::Ui)) {
    let (rect, _) = ui.allocate_exact_size(size, Sense::hover());
    let mut child = ui.new_child(
        egui::UiBuilder::new()
            .max_rect(rect)
            .layout(Layout::top_down(Align::Min)),
    );
    child.set_clip_rect(rect.intersect(ui.clip_rect()));
    add(&mut child);
}

pub(super) fn rail(app: &mut SweepLoomApp, ui: &mut egui::Ui) {
    let tally = counts(&app.vault.data.summaries);
    let tags = tags(&app.vault.data.summaries);
    ui.set_width(160.0);
    ui.spacing_mut().item_spacing.y = 0.0;
    let row = |ui: &mut egui::Ui, filter: Filter, label: &str, count: usize, view: &mut View| {
        let on = view.filter == filter;
        let (rect, response) =
            ui.allocate_exact_size(vec2(ui.available_width(), 28.0), Sense::click());
        if on || response.hovered() {
            let fill = if on {
                theme::accent_soft().gamma_multiply(0.25)
            } else {
                ui.visuals().widgets.hovered.weak_bg_fill
            };
            ui.painter().rect_filled(rect, theme::RADIUS, fill);
        }
        let ink = ui.visuals().text_color();
        let font = egui::FontId::proportional(13.5);
        ui.painter().text(
            rect.left_center() + vec2(8.0, 0.0),
            egui::Align2::LEFT_CENTER,
            label,
            font.clone(),
            ink,
        );
        ui.painter().text(
            rect.right_center() - vec2(8.0, 0.0),
            egui::Align2::RIGHT_CENTER,
            count.to_string(),
            font,
            theme::muted(ui),
        );
        if widgets::pointer(response).clicked() {
            view.filter = filter;
        }
    };
    let view = &mut app.vault.view;
    row(ui, Filter::All, "All items", tally.all, view);
    row(ui, Filter::Favorites, "Favorites", tally.favorites, view);
    for (slot, cat) in CATEGORIES.iter().enumerate() {
        row(
            ui,
            Filter::Category(*cat),
            category_plural(*cat),
            tally.per[slot],
            view,
        );
    }
    ui.add_space(6.0);
    row(
        ui,
        Filter::Attention,
        "Needs attention",
        tally.attention,
        view,
    );
    row(ui, Filter::Trash, "Trash", tally.trash, view);
    if !tags.is_empty() {
        ui.add_space(6.0);
        parts::muted(ui, "TAGS");
        for tag in tags.iter().take(8) {
            row(ui, Filter::Tag(tag.clone()), tag, 0, view);
        }
    }
}
