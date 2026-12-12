//! Small drawing helpers shared by the Vault modules: icon buttons, a centred card, the monogram
//! tile, a muted label and the three-dot button.

use eframe::egui::{
    self, Align, Align2, Color32, FontId, Layout, Rect, RichText, Sense, UiBuilder, vec2,
};
use sweeploom_vault::Category;

use crate::icons::{self, Glyph, VaultGlyph};
use crate::theme::{self, Tone};
use crate::widgets;

/// A 24-pt button that paints a glyph. The tooltip names it.
pub(super) fn icon_button(
    ui: &mut egui::Ui,
    glyph: Glyph,
    tip: &str,
    enabled: bool,
) -> egui::Response {
    let sense = if enabled {
        Sense::click()
    } else {
        Sense::hover()
    };
    let (rect, response) = ui.allocate_exact_size(vec2(24.0, 24.0), sense);
    let hot = enabled && response.hovered();
    if hot {
        ui.painter().rect_filled(
            rect,
            theme::RADIUS,
            ui.visuals().widgets.hovered.weak_bg_fill,
        );
    }
    let ink = match (enabled, hot) {
        (false, _) => theme::muted(ui).gamma_multiply(0.5),
        (true, true) => ui.visuals().text_color(),
        (true, false) => theme::muted(ui),
    };
    icons::paint(ui.painter(), glyph, rect.shrink(4.0), ink);
    let response = response.on_hover_text(tip);
    if enabled {
        widgets::pointer(response)
    } else {
        response
    }
}

/// The three-dot menu button.
pub(super) fn dots_button(ui: &mut egui::Ui, tip: &str) -> egui::Response {
    let (rect, response) = ui.allocate_exact_size(vec2(24.0, 24.0), Sense::click());
    if response.hovered() {
        ui.painter().rect_filled(
            rect,
            theme::RADIUS,
            ui.visuals().widgets.hovered.weak_bg_fill,
        );
    }
    let ink = if response.hovered() {
        ui.visuals().text_color()
    } else {
        theme::muted(ui)
    };
    for step in [-5.0_f32, 0.0, 5.0] {
        ui.painter()
            .circle_filled(rect.center() + vec2(step, 0.0), 1.6, ink);
    }
    widgets::pointer(response.on_hover_text(tip))
}

/// A card of `size`, centred in what is left of the page and clipped to it.
pub(super) fn centered_card(ui: &mut egui::Ui, size: egui::Vec2, add: impl FnOnce(&mut egui::Ui)) {
    let avail = ui.available_rect_before_wrap();
    let size = vec2(size.x.min(avail.width()), size.y.min(avail.height()));
    let rect = Rect::from_center_size(avail.center(), size);
    ui.allocate_rect(avail, Sense::hover());
    let mut child = ui.new_child(
        UiBuilder::new()
            .max_rect(rect)
            .layout(Layout::top_down(Align::Center)),
    );
    child.set_clip_rect(rect.intersect(ui.clip_rect()));
    widgets::card_frame(&child)
        .inner_margin(egui::Margin::same(20))
        .show(&mut child, |ui| {
            ui.set_width(rect.width() - 40.0);
            add(ui);
        });
}

/// Muted 12-pt label.
pub(super) fn muted(ui: &mut egui::Ui, text: &str) -> egui::Response {
    ui.add(egui::Label::new(RichText::new(text).size(12.0).color(theme::muted(ui))).truncate())
}

/// A sentence in a tone, wrapping.
pub(super) fn tone_line(ui: &mut egui::Ui, text: &str, tone: Tone) -> egui::Response {
    ui.add(egui::Label::new(RichText::new(text).size(12.5).color(theme::tone(ui, tone))).wrap())
}

/// The big glyph at the top of a card.
pub(super) fn hero(ui: &mut egui::Ui, glyph: Glyph, size: f32) {
    let ink = theme::accent();
    let (rect, _) = ui.allocate_exact_size(vec2(size, size), Sense::hover());
    icons::paint(ui.painter(), glyph, rect, ink);
}

/// Show a folder in the file manager. Does nothing when it is not a folder.
pub(super) fn open_folder(path: &std::path::Path) {
    if !path.is_dir() {
        return;
    }
    if crate::edition::STORE {
        let _ = crate::edition::bridge::reveal(&[path.to_path_buf()]);
        return;
    }
    let program = if cfg!(windows) {
        "explorer.exe"
    } else if cfg!(target_os = "macos") {
        "/usr/bin/open"
    } else {
        "xdg-open"
    };
    let _ = std::process::Command::new(program).arg(path).spawn();
}

/// The key glyph.
pub(super) const fn key() -> Glyph {
    Glyph::Vault(VaultGlyph::Key)
}

/// A colour per category, from the series palette.
#[must_use]
pub(super) fn tint(ui: &egui::Ui, category: Category) -> Color32 {
    let slot = match category {
        Category::Login => 0,
        Category::Password => 1,
        Category::Token => 2,
        Category::Passkey => 3,
        Category::Note => 4,
        Category::Card => 5,
        Category::Identity => 6,
    };
    theme::series(ui, slot)
}

/// A square tile with the first letter of `title`.
pub(super) fn monogram(ui: &mut egui::Ui, rect: Rect, title: &str, category: Category) {
    let letter = title
        .chars()
        .find(|ch| ch.is_alphanumeric())
        .map_or_else(|| "?".to_owned(), |ch| ch.to_uppercase().collect());
    let fill = tint(ui, category);
    ui.painter().rect_filled(rect, 8.0, fill);
    ui.painter().text(
        rect.center(),
        Align2::CENTER_CENTER,
        letter,
        FontId::proportional(rect.height() * 0.47),
        Color32::WHITE,
    );
}

/// "Login", "API token" and so on.
#[must_use]
pub(super) const fn category_name(category: Category) -> &'static str {
    match category {
        Category::Login => "Login",
        Category::Password => "Password",
        Category::Token => "API token",
        Category::Passkey => "Passkey",
        Category::Note => "Secure note",
        Category::Card => "Card",
        Category::Identity => "Identity",
    }
}

/// The plural for filters and the rail.
#[must_use]
pub(super) const fn category_plural(category: Category) -> &'static str {
    match category {
        Category::Login => "Logins",
        Category::Password => "Passwords",
        Category::Token => "API tokens",
        Category::Passkey => "Passkeys",
        Category::Note => "Secure notes",
        Category::Card => "Cards",
        Category::Identity => "Identities",
    }
}

/// Every category, in menu order.
pub(super) const CATEGORIES: [Category; 7] = [
    Category::Login,
    Category::Password,
    Category::Token,
    Category::Passkey,
    Category::Note,
    Category::Card,
    Category::Identity,
];

/// A short age such as "3 days ago" from two unix-millisecond times.
#[must_use]
pub(super) fn ago(now_ms: i64, then_ms: i64) -> String {
    let secs = now_ms.saturating_sub(then_ms).max(0) / 1000;
    let (n, unit) = match secs {
        0..=59 => return "just now".to_owned(),
        60..=3599 => (secs / 60, "minute"),
        3600..=86_399 => (secs / 3600, "hour"),
        86_400..=2_591_999 => (secs / 86_400, "day"),
        2_592_000..=31_535_999 => (secs / 2_592_000, "month"),
        _ => (secs / 31_536_000, "year"),
    };
    format!("{n} {unit}{} ago", if n == 1 { "" } else { "s" })
}

/// 8 hex characters for the id of a custom field. Not a secret: the process hasher keys are enough.
#[must_use]
pub(super) fn random_hex8() -> String {
    use std::hash::BuildHasher;
    let word = std::hash::RandomState::new().hash_one(std::time::SystemTime::now());
    format!("{:08x}", word as u32)
}

/// A date such as "12 Mar 2026" from unix milliseconds (UTC).
#[must_use]
pub(super) fn date_text(ms: i64) -> String {
    const MONTHS: [&str; 12] = [
        "Jan", "Feb", "Mar", "Apr", "May", "Jun", "Jul", "Aug", "Sep", "Oct", "Nov", "Dec",
    ];
    // Civil date from days since 1970-01-01 (Howard Hinnant's algorithm).
    let days = ms.div_euclid(86_400_000) + 719_468;
    let era = days.div_euclid(146_097);
    let doe = days.rem_euclid(146_097);
    let yoe = (doe - doe / 1460 + doe / 36_524 - doe / 146_096) / 365;
    let doy = doe - (365 * yoe + yoe / 4 - yoe / 100);
    let mp = (5 * doy + 2) / 153;
    let day = doy - (153 * mp + 2) / 5 + 1;
    let month = if mp < 10 { mp + 3 } else { mp - 9 };
    let year = yoe + era * 400 + i64::from(month <= 2);
    format!("{day} {} {year}", MONTHS[(month - 1) as usize])
}

/// Strip control and bidirectional characters and cut to `max` characters (A.8 approvals).
#[must_use]
pub(super) fn plain(text: &str, max: usize) -> String {
    let clean: String = text
        .chars()
        .filter(|ch| {
            !ch.is_control()
                && !matches!(*ch, '\u{200e}' | '\u{200f}' | '\u{202a}'..='\u{202e}' | '\u{2066}'..='\u{2069}')
        })
        .collect();
    if clean.chars().count() <= max {
        clean
    } else {
        let cut: String = clean.chars().take(max.saturating_sub(1)).collect();
        format!("{cut}\u{2026}")
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn ages_read_plainly() {
        let day = 86_400_000;
        assert_eq!(ago(10 * day, 10 * day), "just now");
        assert_eq!(ago(10 * day, 7 * day), "3 days ago");
        assert_eq!(ago(10 * day, 9 * day), "1 day ago");
        assert_eq!(ago(800 * day, 0), "2 years ago");
    }

    #[test]
    fn dates_are_civil_utc() {
        assert_eq!(date_text(0), "1 Jan 1970");
        assert_eq!(date_text(1_773_273_600_000), "12 Mar 2026");
        assert_eq!(date_text(951_782_400_000), "29 Feb 2000");
    }

    #[test]
    fn plain_text_loses_control_and_direction_marks_and_is_cut() {
        assert_eq!(plain("a\u{202e}b\nc", 10), "abc");
        assert_eq!(plain("abcdefghij", 5), "abcd\u{2026}");
    }
}
