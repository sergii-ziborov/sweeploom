//! Header and modal tab glyphs. Same stroke rule as `icons::paint`.

use eframe::egui::{self, Color32, Pos2, Rect, Shape, Stroke, StrokeKind};

#[path = "icons_more_paint.rs"]
mod paint2;
#[path = "icons_watch.rs"]
mod paint3;

/// Glyphs for header tabs and the Inspector modal. Screens that declare tabs pick them.
#[allow(dead_code)]
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash)]
pub enum TabGlyph {
    /// Stacked output.
    Layers,
    /// Docker box.
    Container,
    /// Phone.
    Phone,
    /// Taped package.
    Package,
    /// App cache.
    AppCache,
    /// Model graph.
    Model,
    /// Archive box.
    Archive,
    /// Heartbeat line.
    Pulse,
    /// Stack of scans.
    ScanStack,
    /// Shell prompt.
    Prompt,
    /// Dot grid.
    Grid,
    /// Process tree.
    Tree,
    /// Two-way flows.
    Flows,
    /// Sankey bands.
    Sankey,
    /// Listening antenna.
    Antenna,
    /// Two tabs.
    TabPair,
    /// Bookmark.
    Bookmark,
    /// Info mark.
    Info,
    /// Close cross.
    Close,
    /// Copy sheets.
    Copy,
    /// Padlock.
    Lock,
    /// Open folder.
    FolderOpen,
    /// Pause bars.
    Pause,
    /// Legend rows.
    Legend,
    /// Watch shield.
    Shield,
    /// Alert triangle.
    Alert,
    /// Rule checklist.
    Rules,
    /// Bin with a lid.
    Trash,
}

impl TabGlyph {
    /// Every glyph, for tests.
    #[cfg(test)]
    pub const ALL: [Self; 28] = [
        Self::Layers,
        Self::Container,
        Self::Phone,
        Self::Package,
        Self::AppCache,
        Self::Model,
        Self::Archive,
        Self::Pulse,
        Self::ScanStack,
        Self::Prompt,
        Self::Grid,
        Self::Tree,
        Self::Flows,
        Self::Sankey,
        Self::Antenna,
        Self::TabPair,
        Self::Bookmark,
        Self::Info,
        Self::Close,
        Self::Copy,
        Self::Lock,
        Self::FolderOpen,
        Self::Pause,
        Self::Legend,
        Self::Shield,
        Self::Alert,
        Self::Rules,
        Self::Trash,
    ];
}

/// Point at fractions `(x, y)` of `rect`.
pub(super) fn at(rect: Rect, x: f32, y: f32) -> Pos2 {
    Pos2::new(
        rect.left() + rect.width() * x,
        rect.top() + rect.height() * y,
    )
}

/// Paint `glyph` into `rect`.
pub fn paint(painter: &egui::Painter, glyph: TabGlyph, rect: Rect, color: Color32) {
    let stroke = Stroke::new((rect.width() * 0.09).clamp(1.1, 1.8), color);
    match glyph {
        TabGlyph::Layers => layers(painter, rect, stroke),
        TabGlyph::Container => container(painter, rect, stroke),
        TabGlyph::Phone => phone(painter, rect, stroke, color),
        TabGlyph::Package => package(painter, rect, stroke),
        TabGlyph::AppCache => app_cache(painter, rect, stroke, color),
        TabGlyph::Model => model(painter, rect, stroke),
        TabGlyph::Archive => archive(painter, rect, stroke),
        TabGlyph::Pulse => pulse(painter, rect, stroke),
        TabGlyph::ScanStack => scan_stack(painter, rect, stroke),
        TabGlyph::Prompt => prompt(painter, rect, stroke),
        TabGlyph::Grid => grid(painter, rect, color),
        TabGlyph::Tree => tree(painter, rect, stroke),
        TabGlyph::Flows => paint2::flows(painter, rect, stroke),
        TabGlyph::Sankey => paint2::sankey(painter, rect, stroke),
        TabGlyph::Antenna => paint2::antenna(painter, rect, stroke, color),
        TabGlyph::TabPair => paint2::tab_pair(painter, rect, stroke),
        TabGlyph::Bookmark => paint2::bookmark(painter, rect, stroke),
        TabGlyph::Info => paint2::info(painter, rect, stroke, color),
        TabGlyph::Close => paint2::close(painter, rect, stroke),
        TabGlyph::Copy => paint2::copy(painter, rect, stroke),
        TabGlyph::Lock => paint2::lock(painter, rect, stroke),
        TabGlyph::FolderOpen => paint2::folder_open(painter, rect, stroke),
        TabGlyph::Pause => paint2::pause(painter, rect, color),
        TabGlyph::Legend => paint2::legend(painter, rect, stroke, color),
        TabGlyph::Shield => paint3::shield(painter, rect, stroke),
        TabGlyph::Alert => paint3::alert(painter, rect, stroke, color),
        TabGlyph::Rules => paint3::rules(painter, rect, stroke),
        TabGlyph::Trash => paint3::trash(painter, rect, stroke),
    }
}

fn line(painter: &egui::Painter, rect: Rect, from: (f32, f32), to: (f32, f32), stroke: Stroke) {
    painter.line_segment([at(rect, from.0, from.1), at(rect, to.0, to.1)], stroke);
}

fn layers(painter: &egui::Painter, rect: Rect, stroke: Stroke) {
    for i in 0..3 {
        let y = 0.36 + 0.22 * i as f32;
        painter.add(Shape::line(
            vec![
                at(rect, 0.06, y),
                at(rect, 0.5, y - 0.26),
                at(rect, 0.94, y),
            ],
            stroke,
        ));
    }
}

fn container(painter: &egui::Painter, rect: Rect, stroke: Stroke) {
    let body = Rect::from_min_max(at(rect, 0.04, 0.3), at(rect, 0.96, 0.86));
    painter.rect_stroke(body, 2.0, stroke, StrokeKind::Middle);
    for x in [0.35, 0.65] {
        line(painter, rect, (x, 0.3), (x, 0.86), stroke);
    }
    line(painter, rect, (0.35, 0.12), (0.35, 0.3), stroke);
}

fn phone(painter: &egui::Painter, rect: Rect, stroke: Stroke, color: Color32) {
    let body = Rect::from_min_max(at(rect, 0.26, 0.04), at(rect, 0.74, 0.96));
    painter.rect_stroke(body, 3.0, stroke, StrokeKind::Middle);
    painter.circle_filled(at(rect, 0.5, 0.82), 1.3, color);
}

fn package(painter: &egui::Painter, rect: Rect, stroke: Stroke) {
    let body = Rect::from_min_max(at(rect, 0.06, 0.1), at(rect, 0.94, 0.92));
    painter.rect_stroke(body, 2.0, stroke, StrokeKind::Middle);
    line(painter, rect, (0.06, 0.38), (0.94, 0.38), stroke);
    line(painter, rect, (0.5, 0.1), (0.5, 0.38), stroke);
}

fn app_cache(painter: &egui::Painter, rect: Rect, stroke: Stroke, color: Color32) {
    painter.rect_stroke(
        rect.shrink(rect.width() * 0.06),
        4.0,
        stroke,
        StrokeKind::Middle,
    );
    painter.circle_filled(rect.center(), rect.width() * 0.12, color);
}

fn model(painter: &egui::Painter, rect: Rect, stroke: Stroke) {
    let hub = at(rect, 0.2, 0.5);
    for (x, y) in [(0.8, 0.2), (0.8, 0.8)] {
        painter.line_segment([hub, at(rect, x, y)], stroke);
        painter.circle_stroke(at(rect, x, y), rect.width() * 0.1, stroke);
    }
    painter.circle_stroke(hub, rect.width() * 0.12, stroke);
}

fn archive(painter: &egui::Painter, rect: Rect, stroke: Stroke) {
    let lid = Rect::from_min_max(at(rect, 0.04, 0.1), at(rect, 0.96, 0.34));
    painter.rect_stroke(lid, 2.0, stroke, StrokeKind::Middle);
    let body = Rect::from_min_max(at(rect, 0.12, 0.34), at(rect, 0.88, 0.92));
    painter.rect_stroke(body, 2.0, stroke, StrokeKind::Middle);
    line(painter, rect, (0.38, 0.55), (0.62, 0.55), stroke);
}

fn pulse(painter: &egui::Painter, rect: Rect, stroke: Stroke) {
    let points = [
        (0.0, 0.5),
        (0.28, 0.5),
        (0.4, 0.14),
        (0.6, 0.86),
        (0.72, 0.5),
        (1.0, 0.5),
    ];
    painter.add(Shape::line(
        points.iter().map(|&(x, y)| at(rect, x, y)).collect(),
        stroke,
    ));
}

fn scan_stack(painter: &egui::Painter, rect: Rect, stroke: Stroke) {
    for i in 0..3 {
        let y = 0.06 + 0.32 * i as f32;
        let row = Rect::from_min_max(at(rect, 0.04, y), at(rect, 0.96, y + 0.24));
        painter.rect_stroke(row, 2.0, stroke, StrokeKind::Middle);
    }
}

fn prompt(painter: &egui::Painter, rect: Rect, stroke: Stroke) {
    painter.add(Shape::line(
        vec![
            at(rect, 0.1, 0.24),
            at(rect, 0.46, 0.5),
            at(rect, 0.1, 0.76),
        ],
        stroke,
    ));
    line(painter, rect, (0.56, 0.78), (0.92, 0.78), stroke);
}

fn grid(painter: &egui::Painter, rect: Rect, color: Color32) {
    for row in 0..3 {
        for col in 0..3 {
            let c = at(rect, 0.14 + 0.36 * col as f32, 0.14 + 0.36 * row as f32);
            painter.circle_filled(c, (rect.width() * 0.08).max(1.1), color);
        }
    }
}

fn tree(painter: &egui::Painter, rect: Rect, stroke: Stroke) {
    let r = rect.width() * 0.09;
    line(painter, rect, (0.5, 0.2), (0.5, 0.48), stroke);
    line(painter, rect, (0.2, 0.48), (0.8, 0.48), stroke);
    for x in [0.2, 0.8] {
        line(painter, rect, (x, 0.48), (x, 0.76), stroke);
        painter.circle_stroke(at(rect, x, 0.82), r, stroke);
    }
    painter.circle_stroke(at(rect, 0.5, 0.14), r, stroke);
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn every_tab_glyph_paints_at_16_px() {
        let ctx = egui::Context::default();
        let _ = ctx.run(egui::RawInput::default(), |ctx| {
            egui::CentralPanel::default().show(ctx, |ui| {
                let rect = Rect::from_min_size(Pos2::new(4.0, 4.0), egui::vec2(16.0, 16.0));
                for glyph in TabGlyph::ALL {
                    paint(ui.painter(), glyph, rect, Color32::WHITE);
                }
            });
        });
    }
}
