//! The password generator popover (A.6, A.8): 320 x 280, anchored under a secret field, or centred
//! in "copy" mode. The placement is a pure function with a test for each edge.

use eframe::egui::{self, Align2, Rect, RichText, vec2};
use sweeploom_vault::{GenSpec, WordSpec, generate, passphrase, strength};
use zeroize::Zeroizing;

use crate::prefs::VaultPrefs;
use crate::theme::{self, Tone};
use crate::widgets;

/// Popover size.
pub(super) const SIZE: egui::Vec2 = vec2(320.0, 280.0);

/// Where the generated value goes.
#[derive(Clone, Debug, PartialEq, Eq)]
pub(crate) enum Target {
    /// Into the edit form's field with this id.
    Field(String),
    /// To the clipboard.
    Copy,
}

/// What the popover asked for.
pub(super) enum Act {
    None,
    Cancel,
    Use(Target, Zeroizing<String>),
}

/// The generator's state. The preview is a secret on screen while the popover is open.
#[derive(Default)]
pub(crate) struct Gen {
    target: Option<Target>,
    anchor: Option<Rect>,
    words: bool,
    spec: GenSpec,
    word_spec: WordSpec,
    preview: Zeroizing<String>,
}

/// Place a popover of `size` under `anchor`, or above it, or centred; right-aligned to the anchor
/// and kept 8 points inside `content`.
#[must_use]
pub(super) fn popover_rect(anchor: Rect, size: egui::Vec2, content: Rect) -> Rect {
    let below = anchor.bottom() + 4.0 + size.y;
    let above = anchor.top() - 4.0 - size.y;
    let y = if below <= content.bottom() {
        anchor.bottom() + 4.0
    } else if above >= content.top() {
        above
    } else {
        content.center().y - size.y / 2.0
    };
    let low = content.left() + 8.0;
    let high = (content.right() - 8.0 - size.x).max(low);
    let x = (anchor.right() - size.x).clamp(low, high);
    Rect::from_min_size(egui::pos2(x, y), size)
}

impl Gen {
    /// Open under a field of the edit form.
    pub(crate) fn open_for(&mut self, field: &str, anchor: Rect, prefs: &VaultPrefs) {
        self.start(Target::Field(field.to_owned()), Some(anchor), prefs);
    }

    /// Open from the settings the person left last time.
    pub(super) fn start(&mut self, target: Target, anchor: Option<Rect>, prefs: &VaultPrefs) {
        self.read_prefs(prefs);
        self.target = Some(target);
        self.anchor = anchor;
        self.refresh();
    }

    /// Close and forget the preview.
    pub(crate) fn close(&mut self) {
        self.target = None;
        self.preview.clear();
    }

    /// The popover is open.
    #[must_use]
    pub(crate) fn is_open(&self) -> bool {
        self.target.is_some()
    }

    /// The preview counts as a secret on screen while the popover is open.
    #[must_use]
    pub(crate) fn preview_shown(&self) -> usize {
        usize::from(self.is_open() && !self.preview.is_empty())
    }

    fn read_prefs(&mut self, prefs: &VaultPrefs) {
        self.words = prefs.gen_words;
        self.spec = GenSpec {
            length: prefs.gen_length.clamp(8, 64) as u8,
            upper: prefs.gen_upper,
            lower: prefs.gen_lower,
            digits: prefs.gen_digits,
            symbols: prefs.gen_symbols,
            avoid_ambiguous: prefs.gen_avoid_ambiguous,
        };
        self.word_spec.words = prefs.gen_word_count.clamp(3, 10) as u8;
    }

    /// Write the choices back.
    pub(super) fn write_prefs(&self, prefs: &mut VaultPrefs) {
        prefs.gen_words = self.words;
        prefs.gen_length = u32::from(self.spec.length);
        prefs.gen_upper = self.spec.upper;
        prefs.gen_lower = self.spec.lower;
        prefs.gen_digits = self.spec.digits;
        prefs.gen_symbols = self.spec.symbols;
        prefs.gen_avoid_ambiguous = self.spec.avoid_ambiguous;
        prefs.gen_word_count = u32::from(self.word_spec.words);
    }

    /// Draw a new value.
    fn refresh(&mut self) {
        if !(self.spec.upper || self.spec.lower || self.spec.digits || self.spec.symbols) {
            self.spec.lower = true;
        }
        self.preview = if self.words {
            passphrase(&self.word_spec)
        } else {
            generate(&self.spec)
        };
    }
}

/// Draw the popover inside `content`. Returns what the person chose.
pub(super) fn draw(ctx: &egui::Context, state: &mut Gen, content: Rect, copy_label: &str) -> Act {
    let Some(target) = state.target.clone() else {
        return Act::None;
    };
    let rect = match state.anchor {
        Some(anchor) => popover_rect(anchor, SIZE, content),
        None => Rect::from_center_size(content.center(), SIZE),
    };
    let mut act = Act::None;
    egui::Area::new(egui::Id::new("vault.gen"))
        .order(egui::Order::Foreground)
        .pivot(Align2::LEFT_TOP)
        .fixed_pos(rect.min)
        .show(ctx, |ui| {
            egui::Frame::popup(ui.style())
                .fill(theme::card_fill(ui))
                .show(ui, |ui| {
                    ui.set_min_size(SIZE - vec2(16.0, 16.0));
                    ui.set_max_size(SIZE - vec2(16.0, 16.0));
                    ui.spacing_mut().item_spacing.y = 6.0;
                    body(ui, state);
                    ui.horizontal(|ui| {
                        if widgets::button(ui, "Cancel", true).clicked() {
                            act = Act::Cancel;
                        }
                        let label = if target == Target::Copy {
                            copy_label
                        } else {
                            "Use"
                        };
                        if widgets::primary_button(ui, label).clicked() {
                            act =
                                Act::Use(target.clone(), Zeroizing::new(state.preview.to_string()));
                        }
                    });
                });
        });
    act
}

fn body(ui: &mut egui::Ui, state: &mut Gen) {
    ui.label(RichText::new("Generate").strong());
    let mut mode = state.words;
    let before = mode;
    widgets::segmented(ui, &mut mode, &[(false, "Random"), (true, "Passphrase")]);
    let mut changed = mode != before;
    state.words = mode;
    ui.horizontal(|ui| {
        ui.add(
            egui::Label::new(RichText::new(state.preview.as_str()).monospace().size(14.0))
                .truncate(),
        );
        ui.with_layout(egui::Layout::right_to_left(egui::Align::Center), |ui| {
            let again = super::parts::icon_button(
                ui,
                crate::icons::Glyph::Vault(crate::icons::VaultGlyph::Sync),
                "Generate another",
                true,
            );
            changed |= again.clicked();
        });
    });
    let score = strength(&state.preview);
    let tone = match score.score {
        0 | 1 => Tone::Warn,
        2 => Tone::Caution,
        _ => Tone::Ok,
    };
    ui.horizontal(|ui| {
        widgets::meter(
            ui,
            f32::from(score.score + 1) / 5.0,
            theme::tone(ui, tone),
            120.0,
            6.0,
        );
        super::parts::muted(
            ui,
            &format!("{} \u{00b7} {:.0} bits", score.label, score.bits),
        );
    });
    changed |= if state.words {
        words_controls(ui, state)
    } else {
        random_controls(ui, state)
    };
    if changed {
        state.refresh();
    }
}

fn random_controls(ui: &mut egui::Ui, state: &mut Gen) -> bool {
    let mut length = i32::from(state.spec.length);
    let mut changed = false;
    ui.horizontal(|ui| {
        ui.label("Length");
        changed |= ui.add(egui::Slider::new(&mut length, 8..=64)).changed();
    });
    state.spec.length = length as u8;
    ui.horizontal(|ui| {
        changed |= widgets::check_label(ui, &mut state.spec.upper, "A-Z").changed();
        changed |= widgets::check_label(ui, &mut state.spec.lower, "a-z").changed();
        changed |= widgets::check_label(ui, &mut state.spec.digits, "0-9").changed();
        changed |= widgets::check_label(ui, &mut state.spec.symbols, "!@#").changed();
    });
    changed |=
        widgets::check_label(ui, &mut state.spec.avoid_ambiguous, "Avoid look-alikes").changed();
    changed
}

fn words_controls(ui: &mut egui::Ui, state: &mut Gen) -> bool {
    let mut words = i32::from(state.word_spec.words);
    let mut changed = false;
    ui.horizontal(|ui| {
        ui.label("Words");
        changed |= ui.add(egui::Slider::new(&mut words, 3..=10)).changed();
    });
    state.word_spec.words = words as u8;
    ui.horizontal(|ui| {
        ui.label("Separator");
        let mut sep = state.word_spec.separator.to_string();
        let edit = ui.add(
            egui::TextEdit::singleline(&mut sep)
                .desired_width(24.0)
                .char_limit(1),
        );
        if edit.changed() {
            state.word_spec.separator = sep.chars().next().unwrap_or('-');
            changed = true;
        }
    });
    ui.horizontal(|ui| {
        changed |=
            widgets::check_label(ui, &mut state.word_spec.capitalize, "Capitalize").changed();
        changed |= widgets::check_label(ui, &mut state.word_spec.digit, "Digit").changed();
    });
    changed
}
#[cfg(test)]
#[path = "vault_gen_tests.rs"]
mod tests;
