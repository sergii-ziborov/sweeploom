//! Keyboard and selection handling of the Ports table.

use eframe::egui::{Key, Modifiers, Ui};

use super::row::{Row, RowId};

/// A selection made elsewhere scrolls its row into view.
pub(super) fn follow(
    ui: &Ui,
    view: &[&Row],
    selected: &Option<RowId>,
    scroll_to: Option<usize>,
) -> Option<usize> {
    let id = ui.id().with("ports-seen-selected");
    let seen: Option<RowId> = ui.data(|data| data.get_temp(id)).flatten();
    ui.data_mut(|data| data.insert_temp(id, *selected));
    if scroll_to.is_none() && *selected != seen {
        return selected.and_then(|key| view.iter().position(|row| row.id == key));
    }
    scroll_to
}

/// Move the cursor. Returns the row to scroll to and whether Enter was pressed.
pub(super) fn keyboard(
    ui: &Ui,
    view: &[&Row],
    selected: &mut Option<RowId>,
) -> (Option<usize>, bool) {
    let Some(last) = view.len().checked_sub(1) else {
        return (None, false);
    };
    let at = selected.and_then(|key| view.iter().position(|row| row.id == key));
    let pressed = |key: Key| ui.input_mut(|input| input.consume_key(Modifiers::NONE, key));
    let target = if pressed(Key::ArrowDown) {
        Some(at.map_or(0, |at| (at + 1).min(last)))
    } else if pressed(Key::ArrowUp) {
        Some(at.map_or(last, |at| at.saturating_sub(1)))
    } else if pressed(Key::PageDown) {
        Some(at.map_or(0, |at| (at + 8).min(last)))
    } else if pressed(Key::PageUp) {
        Some(at.map_or(0, |at| at.saturating_sub(8)))
    } else if pressed(Key::Home) {
        Some(0)
    } else if pressed(Key::End) {
        Some(last)
    } else {
        None
    };
    let enter = pressed(Key::Enter);
    if let Some(index) = target {
        *selected = view.get(index).map(|row| row.id);
    }
    (target, enter && selected.is_some())
}
