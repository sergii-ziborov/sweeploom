//! The panel's sections (D.2): header, meter line, tiles, status rows, Go-to chips, footer.
//!
//! Every section is a fixed-height allocation from `model`, so the painted height equals
//! `PanelInput::content_height`. Elements return the action a click chose.

use eframe::egui::{self, Align, CursorIcon, Rect, Sense, pos2, vec2};

use super::actions::Action;
use super::model::{
    self, FOOT_H, GAP, HEADER_H, LABEL_H, METER_H, PAD, PanelInput, ROW_H, TILE_H, TILES_H, Tile,
    WIDTH,
};
use super::paint;
use crate::icons::{self, Glyph, TabGlyph, VaultGlyph};
use crate::theme;
use crate::widgets::Tone;

#[path = "rows_status.rs"]
mod status;

/// One frame of drawing: the cursor, who has keyboard focus and what was clicked.
struct Pass<'a> {
    ui: &'a mut egui::Ui,
    input: &'a PanelInput,
    focused: Option<Action>,
    picked: Option<Action>,
    /// Top of the next section.
    y: f32,
    left: f32,
}

/// Draw the whole panel body into `ui`. `focus` indexes `PanelInput::focus_items`.
pub(crate) fn draw(ui: &mut egui::Ui, input: &PanelInput, focus: Option<usize>) -> Option<Action> {
    ui.spacing_mut().item_spacing = vec2(0.0, 0.0);
    let (outer, _) = ui.allocate_exact_size(vec2(WIDTH, input.content_height()), Sense::hover());
    let focused = focus.and_then(|at| input.focus_items().get(at).cloned());
    let mut pass = Pass {
        ui,
        input,
        focused,
        picked: None,
        y: outer.top(),
        left: outer.left(),
    };
    pass.header();
    pass.meter();
    pass.gap();
    pass.tiles();
    pass.gap();
    pass.status_rows();
    pass.gap();
    pass.go_to();
    pass.gap();
    pass.footer();
    pass.picked
}

impl Pass<'_> {
    /// A rectangle `h` tall at the cursor, `x0..x1` wide (panel coordinates).
    fn band(&self, x0: f32, x1: f32, h: f32) -> Rect {
        Rect::from_min_max(
            pos2(self.left + x0, self.y),
            pos2(self.left + x1, self.y + h),
        )
    }

    fn inner(&self, h: f32) -> Rect {
        self.band(PAD, WIDTH - PAD, h)
    }

    fn gap(&mut self) {
        let mid = self.y + GAP / 2.0;
        paint::divider(self.ui, self.left + PAD, self.left + WIDTH - PAD, mid);
        self.y += GAP;
    }

    fn muted(&self) -> egui::Color32 {
        theme::muted(self.ui)
    }

    fn ink(&self) -> egui::Color32 {
        self.ui.visuals().strong_text_color()
    }

    /// A clickable area. Returns true when clicked; draws the hover or focus fill under it.
    fn button(&mut self, rect: Rect, id: &str, action: &Action, enabled: bool) -> egui::Response {
        let sense = if enabled {
            Sense::click()
        } else {
            Sense::hover()
        };
        let response = self.ui.interact(rect, self.ui.id().with(id), sense);
        if enabled {
            let response = response.on_hover_cursor(CursorIcon::PointingHand);
            if response.clicked() {
                self.picked = Some(action.clone());
            }
            let focused = self.focused.as_ref() == Some(action);
            paint::highlight(self.ui, rect, response.hovered(), focused);
            return response;
        }
        response
    }

    fn glyph(&self, glyph: Glyph, center: egui::Pos2, size: f32, color: egui::Color32) {
        let rect = Rect::from_center_size(center, vec2(size, size));
        icons::paint(self.ui.painter(), glyph, rect, color);
    }

    fn header(&mut self) {
        let rect = self.band(0.0, WIDTH, HEADER_H);
        let mark = Rect::from_min_size(
            pos2(rect.left() + PAD, rect.center().y - 10.0),
            vec2(20.0, 20.0),
        );
        let mut child = self.ui.new_child(egui::UiBuilder::new().max_rect(mark));
        crate::mark::show(&mut child, 20.0);
        let name = Rect::from_min_max(
            pos2(mark.right() + 8.0, rect.top()),
            pos2(rect.right() - 90.0, rect.bottom()),
        );
        paint::text(self.ui, name, "SweepLoom", 15.0, self.ink(), Align::Min);
        let (label, tone) = if self.input.live {
            ("Live", Tone::Ok)
        } else {
            ("Idle", Tone::Muted)
        };
        paint::pill(self.ui, rect.right() - PAD, rect.center().y, label, tone);
        self.y += HEADER_H;
    }

    fn meter(&mut self) {
        let Some(line) = &self.input.meter_line else {
            return;
        };
        let rect = self.inner(METER_H);
        paint::text(self.ui, rect, line, 12.0, self.muted(), Align::Min);
        self.y += METER_H;
    }

    fn tiles(&mut self) {
        let tiles = self.input.tiles();
        let count = tiles.len() as f32;
        let width = (WIDTH - 2.0 * PAD - GAP * (count - 1.0)) / count;
        for (index, tile) in tiles.iter().enumerate() {
            let x0 = PAD + index as f32 * (width + GAP);
            let rect = self.band(x0, x0 + width, TILE_H);
            self.tile(rect, tile);
        }
        self.y += TILES_H;
    }

    fn tile(&mut self, rect: Rect, tile: &Tile) {
        let id = format!("tile-{}", tile.label);
        let response = self.button(rect, &id, &tile.action, tile.enabled);
        let (glyph, tip) = match tile.action {
            Action::QuickFill => (
                Glyph::Tab(TabGlyph::Prompt),
                format!(
                    "Tip: press {} in the sign-in window to type a login.",
                    self.input.fill_key
                ),
            ),
            Action::LockToggle => (Glyph::Tab(TabGlyph::Lock), String::new()),
            _ => (
                Glyph::Vault(VaultGlyph::Sync),
                if tile.enabled {
                    String::new()
                } else {
                    "Connect a drive that is set up in Drive Sync.".to_owned()
                },
            ),
        };
        if !tip.is_empty() {
            response.on_hover_text(tip);
        }
        let (icon, text) = if tile.enabled {
            (theme::accent(), self.ink())
        } else {
            (self.muted(), self.muted())
        };
        self.glyph(glyph, pos2(rect.center().x, rect.top() + 18.0), 20.0, icon);
        let caption = Rect::from_min_max(
            pos2(rect.left() + 4.0, rect.top() + 32.0),
            pos2(rect.right() - 4.0, rect.bottom() - 4.0),
        );
        paint::text(self.ui, caption, tile.label, 12.0, text, Align::Center);
    }

    fn go_to(&mut self) {
        let label = self.inner(LABEL_H);
        let label = Rect::from_min_max(pos2(label.left() + 2.0, label.top()), label.max);
        paint::text(self.ui, label, "GO TO", 10.5, self.muted(), Align::Min);
        self.y += LABEL_H;
        let chip_w = (WIDTH - 2.0 * PAD - 2.0 * GAP) / model::PER_ROW as f32;
        for row in self.input.nav.chunks(model::PER_ROW) {
            for (index, nav) in row.iter().enumerate() {
                let x0 = PAD + index as f32 * (chip_w + GAP);
                let cell = self.band(x0, x0 + chip_w, ROW_H);
                let rect = cell.shrink2(vec2(0.0, 2.0));
                self.button(
                    rect,
                    &format!("go-{}", nav.label()),
                    &Action::Go(*nav),
                    true,
                );
                self.glyph(
                    nav.glyph(),
                    pos2(rect.left() + 14.0, rect.center().y),
                    14.0,
                    theme::accent(),
                );
                let text = Rect::from_min_max(
                    pos2(rect.left() + 28.0, rect.top()),
                    pos2(rect.right() - 4.0, rect.bottom()),
                );
                paint::text(self.ui, text, nav.label(), 12.0, self.ink(), Align::Min);
            }
            self.y += ROW_H;
        }
    }

    fn footer(&mut self) {
        let open = if self.input.hidden {
            "Open SweepLoom"
        } else {
            "Hide SweepLoom"
        };
        self.foot(open, "O", Glyph::Overview, &Action::ToggleWindow);
        self.foot(
            "Quit SweepLoom",
            "Q",
            Glyph::Tab(TabGlyph::Close),
            &Action::Quit,
        );
    }

    fn foot(&mut self, label: &str, hint: &str, glyph: Glyph, action: &Action) {
        let rect = self.inner(FOOT_H);
        self.button(rect, &format!("foot-{hint}"), action, true);
        self.glyph(
            glyph,
            pos2(rect.left() + 15.0, rect.center().y),
            14.0,
            theme::accent(),
        );
        let text = Rect::from_min_max(
            pos2(rect.left() + 30.0, rect.top()),
            pos2(rect.right() - 40.0, rect.bottom()),
        );
        paint::text(self.ui, text, label, 12.0, self.ink(), Align::Min);
        let key = Rect::from_min_max(
            pos2(rect.right() - 36.0, rect.top()),
            pos2(rect.right() - 8.0, rect.bottom()),
        );
        paint::text(self.ui, key, hint, 11.0, self.muted(), Align::Max);
        self.y += FOOT_H;
    }
}
