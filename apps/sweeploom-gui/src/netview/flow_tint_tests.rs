//! Row tints keep their text readable: WCAG contrast of the row text on every tint,
//! hovered or not, and of every state pill, in the light and the dark theme.

use eframe::egui::Color32;

use super::flow_tint::{Tint, fill, ink};
use crate::theme::{self, Tone};

/// WCAG relative luminance of an sRGB color.
fn luminance(color: Color32) -> f64 {
    let lin = |c: u8| {
        let c = f64::from(c) / 255.0;
        if c <= 0.039_28 {
            c / 12.92
        } else {
            ((c + 0.055) / 1.055).powf(2.4)
        }
    };
    0.2126 * lin(color.r()) + 0.7152 * lin(color.g()) + 0.0722 * lin(color.b())
}

fn contrast(a: Color32, b: Color32) -> f64 {
    let (hi, lo) = (
        luminance(a).max(luminance(b)),
        luminance(a).min(luminance(b)),
    );
    (hi + 0.05) / (lo + 0.05)
}

#[test]
fn text_stays_readable_on_every_tint_and_pill_in_both_themes() {
    let all = [
        Tint::Selected,
        Tint::Closed,
        Tint::Loopback,
        Tint::Closing,
        Tint::Listening,
        Tint::Dns,
        Tint::Udp,
        Tint::Web,
        Tint::Tcp,
        Tint::Plain,
    ];
    for dark in [true, false] {
        let ctx = eframe::egui::Context::default();
        let mode = if dark {
            crate::prefs::ThemeMode::Dark
        } else {
            crate::prefs::ThemeMode::Light
        };
        theme::apply(&ctx, mode, 1.0);
        let _ = ctx.run(eframe::egui::RawInput::default(), |ctx| {
            eframe::egui::CentralPanel::default().show(ctx, |ui| {
                let card = theme::card_fill(ui);
                for tint in all {
                    for hovered in [false, true] {
                        // Closed rows draw their text muted.
                        let ink = ink(ui, tint == Tint::Closed);
                        let fill = match fill(ui, tint, hovered) {
                            color if color == Color32::TRANSPARENT => card,
                            color => color,
                        };
                        let ratio = contrast(ink, fill);
                        assert!(
                            ratio >= 4.5,
                            "dark={dark} {tint:?} hover={hovered}: {ratio:.2}"
                        );
                    }
                }
                for tone in [Tone::Ok, Tone::Caution, Tone::Info, Tone::Warn, Tone::Muted] {
                    let ratio = contrast(theme::tone(ui, tone), theme::tone_bg(ui, tone));
                    assert!(ratio >= 4.5, "dark={dark} pill {tone:?}: {ratio:.2}");
                }
            });
        });
    }
}
