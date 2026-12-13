//! Timeline keys: Left, Right, Shift+Left, Shift+Right, Shift+Home, Shift+End,
//! Esc and Space.
//!
//! The tables use plain Home and End for the first and last row, so the
//! timeline takes the Shift variants. egui matches Shift logically (a pattern
//! without Shift also matches Shift+Key), so the Shift keys are consumed first.

use eframe::egui::{self, Key, Modifiers};

use super::{keys_blocked, oldest, pause, resume, seek, step, step_secs};
use crate::app::SweepLoomApp;

#[cfg(test)]
#[path = "keys_tests.rs"]
mod tests;

/// Seconds a Shift+arrow moves.
const JUMP_SECS: i64 = 10;

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
enum Act {
    Oldest,
    Live,
    Secs(i64),
    Frame(i32),
    Toggle,
}

/// Which key was pressed this frame, consumed so no table sees it. `rewound`
/// gates Esc, `free` gates Space (no widget has the keyboard focus).
fn pressed(input: &mut egui::InputState, rewound: bool, free: bool) -> Option<Act> {
    // Alt+arrows belong to the platform (back and forward).
    if input.modifiers.alt {
        return None;
    }
    let shift = Modifiers::SHIFT;
    let plain = Modifiers::NONE;
    if input.consume_key(shift, Key::Home) {
        Some(Act::Oldest)
    } else if input.consume_key(shift, Key::End) {
        Some(Act::Live)
    } else if input.consume_key(shift, Key::ArrowLeft) {
        Some(Act::Secs(-JUMP_SECS))
    } else if input.consume_key(shift, Key::ArrowRight) {
        Some(Act::Secs(JUMP_SECS))
    } else if input.consume_key(plain, Key::ArrowLeft) {
        Some(Act::Frame(-1))
    } else if input.consume_key(plain, Key::ArrowRight) {
        Some(Act::Frame(1))
    } else if rewound && input.consume_key(plain, Key::Escape) {
        Some(Act::Live)
    } else if free && input.consume_key(plain, Key::Space) {
        Some(Act::Toggle)
    } else {
        None
    }
}

/// Consume the timeline keys. Runs before the page draws, so no table sees
/// them first.
pub(crate) fn keys(ctx: &egui::Context, app: &mut SweepLoomApp) {
    if keys_blocked(app, ctx) {
        return;
    }
    let rewound = app.rewind.is_rewound();
    let free = ctx.memory(|memory| memory.focused()).is_none();
    let Some(act) = ctx.input_mut(|input| pressed(input, rewound, free)) else {
        return;
    };
    match act {
        Act::Oldest => {
            if let Some(oldest) = oldest(app) {
                seek(app, oldest);
            }
        }
        Act::Live => resume(app),
        Act::Secs(secs) => step_secs(app, secs),
        Act::Frame(dir) => step(app, dir),
        Act::Toggle if rewound => resume(app),
        Act::Toggle => pause(app),
    }
}
