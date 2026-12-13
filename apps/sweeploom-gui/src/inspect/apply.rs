//! Fold the actions a frame produced into the modal state. Returns false to close.

use eframe::egui;

use super::{Action, Open};
use crate::app::SweepLoomApp;

pub(super) fn run(
    ctx: &egui::Context,
    app: &mut SweepLoomApp,
    open: &mut Open,
    actions: Vec<Action>,
) -> bool {
    let mut keep = true;
    for action in actions {
        match action {
            Action::Close => keep = false,
            Action::Alert(id) => {
                // open is taken out of the app here: dropping it (keep = false)
                // is what closes the modal, so it cannot reappear over Watch.
                keep = false;
                crate::watch::open_alert(app, id);
            }
            Action::Scope(scope) => {
                open.scope = scope;
                open.confirm_stop = false;
                open.last_at = None;
            }
            Action::Tab(tab) => open.tab = tab,
            Action::Subject(subject, scope) => replace_subject(open, subject, scope),
            Action::Filter(filter) => open.net.filter = filter,
            Action::DiskFilter(filter) => open.disk_ui.filter = filter,
            Action::ToggleFolder(path) => {
                if !open.disk_ui.expanded.remove(&path) {
                    open.disk_ui.expanded.insert(path);
                }
            }
            Action::RefreshDisk => app.inspect.disk.refresh(),
            Action::ConfirmStop(on) => {
                // Stopping acts on now: a rewound click goes back to live and looks again.
                open.confirm_stop = on && super::rewind_view::confirm_stop(app, open);
            }
            Action::Seek(at) => crate::rewind::seek(app, at),
            Action::BackToLive => crate::rewind::resume(app),
            Action::Copy(text) => ctx.copy_text(text),
            Action::OpenPath(path) => {
                app.reveal_paths(&[path]);
                open.note = app.action_message.take();
            }
            Action::Stop(keys) => {
                crate::screens::apply_stop(app, &keys, false);
                open.confirm_stop = false;
                open.note = app.action_message.clone();
            }
        }
    }
    keep
}

/// Switching subject drops everything that described the old one.
fn replace_subject(open: &mut Open, subject: super::Subject, scope: super::Scope) {
    if open.subject != subject {
        open.net = crate::netview::ModalNet::default();
    }
    open.subject = subject;
    open.scope = scope;
    open.confirm_stop = false;
    open.ghost = None;
    open.last = None;
    open.last_at = None;
    open.gone_since = None;
    open.note = None;
}
