//! Stroke glyphs of the Vault, Drive Sync and tray screens. Frozen (Vault P0).
//!
//! Same style as `icons`: thin strokes, no fills but the dots, nothing outside the rect.
//!
//! Most glyphs are first used by the Vault, Drive Sync and tray packages, so dead-code
//! warnings are off for the module.
#![allow(dead_code)]

use std::f32::consts::{PI, TAU};

use eframe::egui::{Color32, Painter, Pos2, Rect, Shape, Stroke, StrokeKind, pos2, vec2};

/// Glyphs of the Vault screens.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum VaultGlyph {
    /// A key: the vault, Items.
    Key,
    /// A favorite.
    Star,
    /// Reveal a secret.
    Eye,
    /// Hide a secret.
    EyeOff,
    /// A payment card.
    Card,
    /// A secure note.
    Note,
    /// An identity.
    Identity,
    /// A removable drive.
    Drive,
    /// Sync arrows.
    Sync,
    /// The password generator.
    Dice,
    /// Time: password age, TOTP period.
    Clock,
    /// The trash.
    Trash,
    /// A website.
    Globe,
}

impl VaultGlyph {
    /// Every glyph, for tests and galleries.
    pub const ALL: [Self; 13] = [
        Self::Key,
        Self::Star,
        Self::Eye,
        Self::EyeOff,
        Self::Card,
        Self::Note,
        Self::Identity,
        Self::Drive,
        Self::Sync,
        Self::Dice,
        Self::Clock,
        Self::Trash,
        Self::Globe,
    ];
}

/// Paint `glyph` into `rect` with `color`.
pub fn paint(painter: &Painter, glyph: VaultGlyph, rect: Rect, color: Color32) {
    let stroke = Stroke::new((rect.width() * 0.09).clamp(1.1, 1.8), color);
    let p = Pen {
        painter,
        rect,
        stroke,
        color,
    };
    match glyph {
        VaultGlyph::Key => p.key(),
        VaultGlyph::Star => p.star(),
        VaultGlyph::Eye => p.eye(false),
        VaultGlyph::EyeOff => p.eye(true),
        VaultGlyph::Card => p.card(),
        VaultGlyph::Note => p.note(),
        VaultGlyph::Identity => p.identity(),
        VaultGlyph::Drive => p.drive(),
        VaultGlyph::Sync => p.sync(),
        VaultGlyph::Dice => p.dice(),
        VaultGlyph::Clock => p.clock(),
        VaultGlyph::Trash => p.trash(),
        VaultGlyph::Globe => p.globe(),
    }
}

/// Everything a painter needs, and points in unit coordinates.
struct Pen<'a> {
    painter: &'a Painter,
    rect: Rect,
    stroke: Stroke,
    color: Color32,
}

impl Pen<'_> {
    /// A point at `(x, y)` in 0..1 of the rect.
    fn at(&self, x: f32, y: f32) -> Pos2 {
        pos2(
            self.rect.left() + self.rect.width() * x,
            self.rect.top() + self.rect.height() * y,
        )
    }

    fn side(&self) -> f32 {
        self.rect.width().min(self.rect.height())
    }

    fn line(&self, a: (f32, f32), b: (f32, f32)) {
        self.painter
            .line_segment([self.at(a.0, a.1), self.at(b.0, b.1)], self.stroke);
    }

    fn path(&self, points: Vec<Pos2>, closed: bool) {
        self.painter.add(if closed {
            Shape::closed_line(points, self.stroke)
        } else {
            Shape::line(points, self.stroke)
        });
    }

    fn arc(&self, center: Pos2, radius: f32, from: f32, to: f32) -> Vec<Pos2> {
        (0..=16)
            .map(|i| {
                let a = from + (to - from) * i as f32 / 16.0;
                center + vec2(a.cos(), a.sin()) * radius
            })
            .collect()
    }

    fn frame(&self, x: (f32, f32), y: (f32, f32), radius: f32) {
        let rect = Rect::from_min_max(self.at(x.0, y.0), self.at(x.1, y.1));
        self.painter
            .rect_stroke(rect, radius, self.stroke, StrokeKind::Middle);
    }

    fn dot(&self, x: f32, y: f32) {
        self.painter
            .circle_filled(self.at(x, y), self.side() * 0.06, self.color);
    }

    fn key(&self) {
        let bow = self.at(0.3, 0.5);
        self.painter
            .circle_stroke(bow, self.side() * 0.2, self.stroke);
        self.line((0.5, 0.5), (0.95, 0.5));
        self.line((0.78, 0.5), (0.78, 0.7));
        self.line((0.92, 0.5), (0.92, 0.66));
    }

    fn star(&self) {
        let center = self.at(0.5, 0.54);
        let points = (0..10)
            .map(|i| {
                let radius = if i % 2 == 0 { 0.46 } else { 0.2 } * self.side();
                let a = -PI / 2.0 + i as f32 * PI / 5.0;
                center + vec2(a.cos(), a.sin()) * radius
            })
            .collect();
        self.path(points, true);
    }

    fn eye(&self, slashed: bool) {
        let lens = |top: bool| {
            (0..=16)
                .map(|i| {
                    let t = i as f32 / 16.0;
                    let lift = 0.3 * (1.0 - (2.0 * t - 1.0).powi(2));
                    self.at(0.05 + 0.9 * t, 0.5 + if top { -lift } else { lift })
                })
                .collect::<Vec<_>>()
        };
        self.path(lens(true), false);
        self.path(lens(false), false);
        self.painter
            .circle_stroke(self.at(0.5, 0.5), self.side() * 0.13, self.stroke);
        if slashed {
            self.line((0.15, 0.9), (0.85, 0.1));
        }
    }

    fn card(&self) {
        self.frame((0.04, 0.96), (0.2, 0.8), 2.0);
        self.line((0.04, 0.4), (0.96, 0.4));
        self.line((0.16, 0.64), (0.4, 0.64));
    }

    fn note(&self) {
        let corner = 0.28;
        self.path(
            vec![
                self.at(0.2, 0.06),
                self.at(0.8 - corner, 0.06),
                self.at(0.8, 0.06 + corner),
                self.at(0.8, 0.94),
                self.at(0.2, 0.94),
            ],
            true,
        );
        self.line((0.8 - corner, 0.06), (0.8 - corner, 0.06 + corner));
        self.line((0.8 - corner, 0.06 + corner), (0.8, 0.06 + corner));
        for y in [0.5, 0.68] {
            self.line((0.32, y), (0.68, y));
        }
    }

    fn identity(&self) {
        self.painter
            .circle_stroke(self.at(0.5, 0.3), self.side() * 0.18, self.stroke);
        let shoulders = self.arc(self.at(0.5, 0.95), self.side() * 0.4, PI, TAU);
        self.path(shoulders, false);
    }

    fn drive(&self) {
        self.frame((0.04, 0.96), (0.3, 0.74), 3.0);
        self.line((0.04, 0.55), (0.96, 0.55));
        self.dot(0.75, 0.65);
        self.line((0.18, 0.65), (0.4, 0.65));
    }

    fn sync(&self) {
        let c = self.at(0.5, 0.5);
        let r = self.side() * 0.36;
        self.path(self.arc(c, r, -PI * 0.9, PI * 0.1), false);
        self.path(self.arc(c, r, PI * 0.1, PI * 1.1), false);
        for end in [PI * 0.1, PI * 1.1] {
            let tip = c + vec2(end.cos(), end.sin()) * r;
            let back = vec2(-end.sin(), end.cos()) * r * 0.45;
            let out = vec2(end.cos(), end.sin()) * r * 0.3;
            self.path(vec![tip + back + out, tip, tip + back * -1.0 + out], false);
        }
    }

    fn dice(&self) {
        self.frame((0.1, 0.9), (0.1, 0.9), 4.0);
        for (x, y) in [(0.3, 0.3), (0.5, 0.5), (0.7, 0.7)] {
            self.dot(x, y);
        }
    }

    fn clock(&self) {
        self.painter
            .circle_stroke(self.at(0.5, 0.5), self.side() * 0.44, self.stroke);
        self.line((0.5, 0.5), (0.5, 0.25));
        self.line((0.5, 0.5), (0.68, 0.6));
    }

    fn trash(&self) {
        self.line((0.1, 0.22), (0.9, 0.22));
        self.line((0.38, 0.22), (0.38, 0.1));
        self.line((0.38, 0.1), (0.62, 0.1));
        self.line((0.62, 0.1), (0.62, 0.22));
        self.path(
            vec![
                self.at(0.2, 0.22),
                self.at(0.27, 0.92),
                self.at(0.73, 0.92),
                self.at(0.8, 0.22),
            ],
            false,
        );
        self.line((0.42, 0.4), (0.42, 0.76));
        self.line((0.58, 0.4), (0.58, 0.76));
    }

    fn globe(&self) {
        let c = self.at(0.5, 0.5);
        self.painter
            .circle_stroke(c, self.side() * 0.44, self.stroke);
        self.line((0.06, 0.5), (0.94, 0.5));
        let meridian = (0..=24)
            .map(|i| {
                let a = TAU * i as f32 / 24.0;
                c + vec2(a.cos() * self.side() * 0.2, a.sin() * self.side() * 0.44)
            })
            .collect();
        self.path(meridian, true);
    }
}

#[cfg(test)]
#[path = "icons_vault_tests.rs"]
mod tests;
