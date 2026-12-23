//! The disk bar: partition segments drawn in proportion. Owner: D3.
//!
//! Each volume segment doubles as a usage meter: the used part is the full fill, the free part
//! is the fill faded toward the card. Unallocated space is a hatched outline. A segment that
//! changes in an operation preview is outlined, and segments slide when the layout changes.
//! Free space in a [`BarPart`] list is a part of kind `Unknown` with `used` unset (see
//! [`is_free`]); the Drives tab and the operation dialogs both build their bars that way.

use eframe::egui::{
    self, Align2, Color32, CornerRadius, FontId, Rect, Sense, Shadow, Stroke, StrokeKind, pos2,
    vec2,
};
use sweeploom_disks::{BarPart, Extent, PartKind};

use super::colors;
use crate::icons::{self, Glyph, TabGlyph};
use crate::theme;

#[path = "bar_geom.rs"]
pub(super) mod geom;

/// Corner radius of a segment.
const RADIUS: f32 = 4.0;

/// How a bar is drawn beyond what a [`BarPart`] says.
#[derive(Clone, Copy, Debug)]
pub(crate) struct BarOpts {
    /// The disk is removable: its data volumes are green-teal.
    pub removable: bool,
    /// Outline of a changed segment; `None` is the accent. Destructive previews pass the warn color.
    pub change: Option<Color32>,
    /// Slide segments to their new place when the layout changes.
    pub animate: bool,
}

impl Default for BarOpts {
    fn default() -> Self {
        Self {
            removable: false,
            change: None,
            animate: true,
        }
    }
}

/// True for unallocated space: no kind, no usage, not the Windows volume.
pub(crate) fn is_free(part: &BarPart) -> bool {
    part.kind == PartKind::Unknown && part.used.is_none() && !part.boot
}

/// Draw `parts` side by side across the available width. Returns the extent of a clicked segment.
pub(crate) fn paint_bar(
    ui: &mut egui::Ui,
    id: egui::Id,
    parts: &[BarPart],
    height: f32,
    selected: Option<Extent>,
) -> Option<Extent> {
    paint_bar_with(ui, id, parts, height, selected, &BarOpts::default(), None).clicked
}

/// What happened on a bar this frame.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub(crate) struct BarOut {
    /// A segment was clicked.
    pub clicked: Option<Extent>,
    /// A segment was right-clicked.
    pub secondary: Option<Extent>,
    /// A segment was double-clicked.
    pub double: Option<Extent>,
}

/// The right-click menu of a segment.
pub(crate) type Menu<'a> = Option<&'a mut dyn FnMut(&mut egui::Ui, &BarPart)>;

/// [`paint_bar`] with options and a right-click menu.
pub(crate) fn paint_bar_with(
    ui: &mut egui::Ui,
    id: egui::Id,
    parts: &[BarPart],
    height: f32,
    selected: Option<Extent>,
    opts: &BarOpts,
    mut menu: Menu<'_>,
) -> BarOut {
    let width = ui.available_width().max(1.0);
    let (rect, _) = ui.allocate_exact_size(vec2(width, height), Sense::hover());
    let sizes: Vec<u64> = parts.iter().map(|part| part.extent.size).collect();
    let spans = geom::spans(&sizes, width, geom::MIN_SEG, geom::GAP);
    let (mut ordinal, mut out, mut chosen) = (0, BarOut::default(), None);
    for (at, (part, &(x, w))) in parts.iter().zip(&spans).enumerate() {
        if w <= 0.0 {
            continue;
        }
        let same = parts[..at]
            .iter()
            .filter(|other| other.extent.offset == part.extent.offset)
            .count();
        let key = id.with(("segment", part.extent.offset, same));
        let (x, w) = if opts.animate {
            let ctx = ui.ctx();
            (
                ctx.animate_value_with_time(key.with("x"), x, 0.25),
                ctx.animate_value_with_time(key.with("w"), w, 0.25),
            )
        } else {
            (x, w)
        };
        let cell = Rect::from_min_size(pos2(rect.left() + x, rect.top()), vec2(w, height));
        let response = ui.interact(cell, key, Sense::click());
        let fill = colors::part_fill_for(ui, part, ordinal, opts.removable);
        if part.kind == PartKind::Basic && !part.boot {
            ordinal += 1;
        }
        paint_segment(ui, cell, part, fill, response.hovered(), opts);
        response.widget_info(|| {
            egui::WidgetInfo::labeled(egui::WidgetType::Button, true, spoken(part))
        });
        response.clone().on_hover_text(tip(part));
        if response.clicked() {
            out.clicked = Some(part.extent);
        }
        if response.secondary_clicked() {
            out.secondary = Some(part.extent);
        }
        if response.double_clicked() {
            out.double = Some(part.extent);
        }
        if let Some(menu) = menu.as_mut() {
            response.context_menu(|ui| menu(ui, part));
        }
        if selected == Some(part.extent) {
            chosen = Some(cell);
        }
    }
    if let Some(cell) = chosen {
        select(ui, cell);
    }
    out
}

/// The glow and outline of the selected segment.
fn select(ui: &egui::Ui, cell: Rect) {
    let corner = CornerRadius::same(RADIUS as u8);
    let glow = Shadow {
        offset: [0, 0],
        blur: 8,
        spread: 0,
        color: theme::accent().gamma_multiply(0.35),
    };
    ui.painter().add(glow.as_shape(cell, corner));
    ui.painter().rect_stroke(
        cell,
        corner,
        Stroke::new(2.0_f32, theme::accent()),
        StrokeKind::Outside,
    );
}

fn paint_segment(ui: &egui::Ui, cell: Rect, part: &BarPart, fill: Color32, hot: bool, o: &BarOpts) {
    let corner = CornerRadius::same(RADIUS as u8);
    let painter = ui.painter();
    if is_free(part) {
        let edge = theme::border_strong(ui).gamma_multiply(0.5);
        painter.rect_stroke(cell, corner, Stroke::new(1.0_f32, edge), StrokeKind::Inside);
        crate::widgets::cells::paint_hatch(ui, cell.shrink(1.0));
        paint_label(ui, cell, part, theme::muted(ui));
        return;
    }
    let fill = if hot {
        theme::lerp(fill, ui.visuals().text_color(), 0.12)
    } else {
        fill
    };
    match part.used {
        Some(used) => {
            painter.rect_filled(cell, corner, colors::free_part(ui, fill));
            let share = used.clamp(0.0, 1.0);
            let mut taken = cell;
            taken.set_width((cell.width() * share).max(if share > 0.0 { 2.0 } else { 0.0 }));
            painter
                .with_clip_rect(taken)
                .rect_filled(cell, corner, fill);
            let mixed = theme::lerp(colors::free_part(ui, fill), fill, share);
            paint_label(ui, cell, part, colors::ink_on(mixed));
        }
        None => {
            painter.rect_filled(cell, corner, fill);
            paint_label(ui, cell, part, colors::ink_on(fill));
        }
    }
    if part.changed {
        let color = o.change.unwrap_or_else(theme::accent);
        painter.rect_stroke(
            cell.expand(1.0),
            corner,
            Stroke::new(2.0_f32, color),
            StrokeKind::Outside,
        );
    }
}

/// The words inside a segment: the full title from 96 pt, the drive letter from 36 pt.
fn label_for(part: &BarPart, width: f32) -> Option<&str> {
    if width >= 96.0 {
        Some(part.title.as_str())
    } else if width >= 36.0 && !is_free(part) {
        part.title.split_whitespace().next()
    } else {
        None
    }
}

fn paint_label(ui: &egui::Ui, cell: Rect, part: &BarPart, ink: Color32) {
    let Some(text) = label_for(part, cell.width()).filter(|text| !text.is_empty()) else {
        return;
    };
    let lock = matches!(
        part.kind,
        PartKind::Efi | PartKind::Msr | PartKind::Recovery
    ) && cell.width() >= 64.0;
    let size = if cell.height() >= 40.0 { 13.0 } else { 12.0 };
    let mut left = cell.left() + 8.0;
    if lock {
        let mark = Rect::from_center_size(pos2(left + 5.0, cell.center().y), vec2(10.0, 10.0));
        icons::paint(ui.painter(), Glyph::Tab(TabGlyph::Lock), mark, ink);
        left += 15.0;
    }
    let at = pos2(left, cell.center().y);
    let font = FontId::proportional(size);
    let text = fit(ui, text, &font, cell.right() - 6.0 - left);
    ui.painter().text(at, Align2::LEFT_CENTER, text, font, ink);
}

/// `text`, shortened with an ellipsis when it is wider than `room`.
fn fit(ui: &egui::Ui, text: &str, font: &FontId, room: f32) -> String {
    let width = |text: &str| {
        ui.painter()
            .layout_no_wrap(text.to_owned(), font.clone(), Color32::WHITE)
            .size()
            .x
    };
    if width(text) <= room {
        return text.to_owned();
    }
    let mut kept: Vec<char> = text.chars().collect();
    while kept.pop().is_some() {
        let shorter: String = kept.iter().collect::<String>().trim_end().to_owned() + "\u{2026}";
        if width(&shorter) <= room {
            return shorter;
        }
    }
    String::new()
}

/// Hover text: title, size, kind and usage.
fn tip(part: &BarPart) -> String {
    let mut text = format!(
        "{}\n{} \u{b7} {}",
        part.title,
        crate::format::format_bytes(part.extent.size),
        if is_free(part) {
            "Unallocated"
        } else {
            part.kind.label()
        }
    );
    if let Some(used) = part.used {
        text.push_str(&format!(" \u{b7} {:.0} % used", used * 100.0));
    }
    text
}

/// What a screen reader says for a segment.
pub(crate) fn spoken(part: &BarPart) -> String {
    let kind = if is_free(part) {
        "unallocated"
    } else {
        part.kind.label()
    };
    let mut text = format!(
        "{}, {}",
        part.title.replace(" \u{b7} ", ", "),
        crate::format::format_bytes(part.extent.size)
    );
    if let Some(used) = part.used {
        text.push_str(&format!(", {:.0} percent used", used * 100.0));
    }
    text.push_str(", ");
    text.push_str(kind);
    if part.boot {
        text.push_str(", boot volume");
    }
    text
}
