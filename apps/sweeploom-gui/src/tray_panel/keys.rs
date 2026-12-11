//! Keyboard for the tray panel (D.3): Tab and arrows move focus, Enter activates, Esc closes and
//! letters run the mnemonics. The pure parts are tested; `read` only turns egui events into them.

use eframe::egui::{self, Key, Modifiers};

use super::actions::Action;
use super::model::PanelInput;

/// A focus move.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(crate) enum Move {
    Next,
    Prev,
    First,
    Last,
}

/// What the keyboard asked for this frame.
#[derive(Debug, Default, PartialEq, Eq)]
pub(crate) struct Pressed {
    /// Esc.
    pub close: bool,
    /// Move focus.
    pub step: Option<Move>,
    /// Enter: activate the focused row.
    pub enter: bool,
    /// A mnemonic letter.
    pub action: Option<Action>,
}

/// The focus index after a move over `count` items. Focus wraps; with nothing focused, `Next`
/// goes to the first item and `Prev` to the last.
pub(crate) fn step(current: Option<usize>, count: usize, mv: Move) -> Option<usize> {
    if count == 0 {
        return None;
    }
    Some(match (mv, current) {
        (Move::First, _) | (Move::Next, None) => 0,
        (Move::Last, _) | (Move::Prev, None) => count - 1,
        (Move::Next, Some(at)) => (at + 1) % count,
        (Move::Prev, Some(at)) => (at + count - 1) % count,
    })
}

/// The action a letter runs, when this panel offers it: Q Quit, O Open or Hide, L Lock or
/// unlock, F Quick Fill, S Sync now.
pub(crate) fn mnemonic(key: Key, input: &PanelInput) -> Option<Action> {
    let wanted = match key {
        Key::Q => Action::Quit,
        Key::O => Action::ToggleWindow,
        Key::L => Action::LockToggle,
        Key::F => Action::QuickFill,
        Key::S => Action::SyncAll,
        _ => return None,
    };
    let offered = matches!(wanted, Action::Quit | Action::ToggleWindow)
        || input
            .tiles()
            .iter()
            .any(|tile| tile.action == wanted && tile.enabled);
    offered.then_some(wanted)
}

/// Take this frame's keys before any widget can.
pub(crate) fn read(ctx: &egui::Context, input: &PanelInput) -> Pressed {
    ctx.input_mut(|state| {
        let mut pressed = Pressed {
            close: state.consume_key(Modifiers::NONE, Key::Escape),
            enter: state.consume_key(Modifiers::NONE, Key::Enter),
            ..Pressed::default()
        };
        let moves = [
            (Modifiers::SHIFT, Key::Tab, Move::Prev),
            (Modifiers::NONE, Key::Tab, Move::Next),
            (Modifiers::NONE, Key::ArrowDown, Move::Next),
            (Modifiers::NONE, Key::ArrowRight, Move::Next),
            (Modifiers::NONE, Key::ArrowUp, Move::Prev),
            (Modifiers::NONE, Key::ArrowLeft, Move::Prev),
            (Modifiers::NONE, Key::Home, Move::First),
            (Modifiers::NONE, Key::End, Move::Last),
        ];
        for (modifiers, key, mv) in moves {
            if state.consume_key(modifiers, key) {
                pressed.step = Some(mv);
            }
        }
        for key in [Key::Q, Key::O, Key::L, Key::F, Key::S] {
            if state.consume_key(Modifiers::NONE, key)
                && let Some(action) = mnemonic(key, input)
            {
                pressed.action = Some(action);
            }
        }
        pressed
    })
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::screens::VaultStatus;
    use crate::tray_panel::model::nav_list;

    fn input(vault: VaultStatus, fill: bool, sync: bool, drives: bool) -> PanelInput {
        PanelInput {
            live: true,
            meter_line: None,
            hidden: false,
            vault,
            fill,
            fill_key: "Ctrl+Alt+P".into(),
            sync,
            drives: if drives {
                vec![crate::tray_panel::tests::drive("d-1", "KEY", true)]
            } else {
                Vec::new()
            },
            nav: nav_list(),
        }
    }

    #[test]
    fn focus_moves_and_wraps() {
        assert_eq!(step(None, 5, Move::Next), Some(0));
        assert_eq!(step(None, 5, Move::Prev), Some(4));
        assert_eq!(step(Some(4), 5, Move::Next), Some(0));
        assert_eq!(step(Some(0), 5, Move::Prev), Some(4));
        assert_eq!(step(Some(2), 5, Move::First), Some(0));
        assert_eq!(step(Some(2), 5, Move::Last), Some(4));
        assert_eq!(step(Some(0), 0, Move::Next), None);
    }

    #[test]
    fn mnemonics_map_to_the_actions_the_panel_offers() {
        let all = input(VaultStatus::Locked, true, true, true);
        assert_eq!(mnemonic(Key::Q, &all), Some(Action::Quit));
        assert_eq!(mnemonic(Key::O, &all), Some(Action::ToggleWindow));
        assert_eq!(mnemonic(Key::L, &all), Some(Action::LockToggle));
        assert_eq!(mnemonic(Key::F, &all), Some(Action::QuickFill));
        assert_eq!(mnemonic(Key::S, &all), Some(Action::SyncAll));
        assert_eq!(mnemonic(Key::X, &all), None);
    }

    #[test]
    fn a_mnemonic_for_a_missing_or_disabled_tile_does_nothing() {
        let store = input(VaultStatus::Locked, false, false, false);
        assert_eq!(mnemonic(Key::F, &store), None);
        assert_eq!(mnemonic(Key::S, &store), None);
        assert_eq!(mnemonic(Key::Q, &store), Some(Action::Quit));
        let no_drive = input(VaultStatus::Locked, true, true, false);
        assert_eq!(mnemonic(Key::S, &no_drive), None);
        assert_eq!(mnemonic(Key::L, &no_drive), Some(Action::LockToggle));
    }
}
