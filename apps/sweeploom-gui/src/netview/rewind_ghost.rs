//! Words for a selection the shown moment does not hold: the ghost row above a
//! table and the banner in a detail pane say the same thing.

use eframe::egui::{self, RichText, Stroke, Ui};
use sweeploom_rewind::{FlowId, Presence, Subject};

use super::flow_history::FlowKey;
use crate::app::SweepLoomApp;
use crate::rewind;
use crate::theme::{self, Tone};

/// How a kind of subject is described: "not open at 14:03:12 · opened 14:04:10".
#[derive(Clone, Copy)]
pub(crate) struct Words {
    /// "open", "listening".
    pub state: &'static str,
}

/// A flow.
pub(crate) const FLOW: Words = Words { state: "open" };
/// A listening port.
pub(crate) const PORT: Words = Words { state: "listening" };

/// The timeline's identity of a flow.
pub(crate) fn flow_id(key: &FlowKey) -> FlowId {
    FlowId {
        owner: key.owner,
        proto: key.proto,
        local: key.local,
        remote: key.remote,
    }
}

/// Where a selected thing stands at the shown moment, in words:
/// `vite · not listening at 14:01:02 · opened 14:02:00`. `None` live, and when
/// the moment does hold it.
pub(crate) fn sentence(
    app: &SweepLoomApp,
    subject: &Subject,
    name: &str,
    words: Words,
) -> Option<String> {
    let shown = rewind::hms(rewind::shown_at(app)?);
    let state = words.state;
    match rewind::presence(app, subject) {
        Presence::Present => None,
        Presence::NotYet { from } => Some(format!(
            "{name} \u{00b7} not {state} at {shown} \u{00b7} opened {}",
            rewind::hms(from)
        )),
        Presence::Gone { at } => Some(format!(
            "{name} \u{00b7} not {state} at {shown} \u{00b7} closed {}",
            rewind::hms(at)
        )),
        Presence::Unknown => Some(format!("{name} \u{00b7} not {state} at {shown}")),
    }
}

/// The selected flow of the screen, when the shown moment does not hold it.
/// `name` comes from the live history when it still knows the flow.
pub(crate) fn flow(app: &SweepLoomApp, key: FlowKey) -> Option<(Subject, String, String)> {
    if app.net.flows.get(&key).is_some() {
        return None;
    }
    let name = match rewind::live(app).flows.get(&key) {
        Some(record) => format!("{} \u{2192} {}", record.process, remote_text(&key)),
        None => remote_text(&key),
    };
    let subject = Subject::Flow(flow_id(&key));
    let text = sentence(app, &subject, &name, FLOW)?;
    Some((subject, name, text))
}

fn remote_text(key: &FlowKey) -> String {
    key.remote
        .map_or_else(|| key.local.to_string(), |remote| remote.to_string())
}

/// A caution box in a detail pane.
pub(crate) fn banner(ui: &mut Ui, text: &str) {
    let color = theme::tone(ui, Tone::Caution);
    egui::Frame::new()
        .fill(theme::tone_bg(ui, Tone::Caution))
        .stroke(Stroke::new(1.0_f32, color.gamma_multiply(0.45)))
        .corner_radius(8)
        .inner_margin(egui::Margin::symmetric(12, 8))
        .show(ui, |ui| {
            ui.set_width(ui.available_width());
            ui.add(egui::Label::new(RichText::new(text).color(color)).wrap());
        });
}
