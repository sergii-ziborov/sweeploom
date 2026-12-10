//! Shared file selection actions and explicit confirmations.
use crate::{app::SweepLoomApp, widgets};
use crossbeam_channel::Receiver;
use eframe::egui;
use std::path::{Path, PathBuf};
use sweeploom_core::{Candidate, DeletionStrategy, UserPolicy};
use sweeploom_exec::{TrashTarget, prepare_trash};

#[path = "disk_actions_fs.rs"]
mod fs;
use fs::{remove_nodes, reveal, trash};
#[path = "disk_dialog.rs"]
mod dialog;
#[path = "disk_pending.rs"]
mod pending;
#[path = "disk_sizes.rs"]
mod sizes;
use pending::{Outcome, Pending};
use sizes::Sizes;

#[derive(Default)]
pub(crate) struct DiskActions {
    pending: Option<Pending>,
    trash_rx: Option<Receiver<(Vec<PathBuf>, Vec<String>)>>,
}

#[derive(Clone)]
pub(crate) enum PathAction {
    Finder(PathBuf),
    Clean(PathBuf),
    Trash(PathBuf),
}

pub(crate) fn can_clean(candidate: &Candidate) -> bool {
    !candidate.safety.is_blocked()
        && candidate.deletion == DeletionStrategy::PermanentGenerated
        && !matches!(
            candidate.user_policy,
            UserPolicy::NeverClean | UserPolicy::Keep | UserPolicy::PinProject
        )
}

pub(crate) fn menu(
    response: &egui::Response,
    path: &Path,
    action: &mut Option<PathAction>,
    trash: bool,
) {
    response.context_menu(|ui| {
        if ui.button(crate::platform::reveal_label()).clicked() {
            *action = Some(PathAction::Finder(path.into()));
            ui.close();
        }
        if ui.button("Clean generated files…").clicked() {
            *action = Some(PathAction::Clean(path.into()));
            ui.close();
        }
        if trash && ui.button(crate::platform::move_to_trash_label()).clicked() {
            *action = Some(PathAction::Trash(path.into()));
            ui.close();
        }
    });
}

pub(crate) fn toolbar(app: &mut SweepLoomApp, ui: &mut egui::Ui, paths: &[PathBuf], trash: bool) {
    let ready = !paths.is_empty() && !app.disk_actions.busy() && app.apply_rx.is_none();
    let count = app.clean_candidates_for(paths).len();
    if widgets::button(ui, &crate::platform::reveal_label(), !paths.is_empty()).clicked() {
        app.reveal_paths(paths);
    }
    let clean_hint = if trash {
        format!(
            "Select regenerable output. Inspect-only or blocked data can be inspected or explicitly moved to the {}.",
            crate::platform::trash_name()
        )
    } else {
        "Select a project with regenerable output, such as target or node_modules.".to_owned()
    };
    if widgets::danger_button(ui, "Clean generated…", ready && count > 0)
        .on_disabled_hover_text(&clean_hint)
        .clicked()
    {
        app.request_clean(app.clean_candidates_for(paths));
    }
    if trash && widgets::danger_button(ui, &crate::platform::move_to_trash_label(), ready).clicked()
    {
        app.request_trash(paths);
    }
    ui.add_space(crate::theme::XS);
    // One piece: in a wrapping toolbar the whole note moves to the next row
    // instead of leaving its last word behind.
    ui.add(
        egui::Label::new(
            egui::RichText::new(format!(
                "{} selected · {count} cleanable artifacts",
                paths.len()
            ))
            .size(12.5)
            .color(crate::theme::muted(ui)),
        )
        .extend(),
    );
}

impl DiskActions {
    pub(crate) fn busy(&self) -> bool {
        self.trash_rx.is_some()
    }

    /// Shot tour only: drop an open confirmation before the next shot.
    #[cfg(debug_assertions)]
    pub(crate) fn close(&mut self) {
        self.pending = None;
    }

    /// Shot tour only: show these sizes instead of walking the demo files.
    #[cfg(debug_assertions)]
    pub(crate) fn demo_sizes(&mut self, values: &[u64]) {
        if let Some(Pending::Trash(_, sizes)) = &mut self.pending {
            *sizes = Sizes::known(values.iter().copied());
        }
    }
}

impl SweepLoomApp {
    pub(crate) fn clean_candidates_for(&self, paths: &[PathBuf]) -> Vec<Candidate> {
        let ai = self
            .ai_offers
            .iter()
            .flatten()
            .flat_map(|offer| offer.entries.iter().map(|entry| &entry.candidate));
        let mut items: Vec<Candidate> = self
            .review
            .iter()
            .map(|row| &row.candidate)
            .chain(ai)
            .filter(|candidate| {
                can_clean(candidate) && paths.iter().any(|path| candidate.path.starts_with(path))
            })
            .cloned()
            .collect();
        items.sort_by_key(|item| item.path.components().count());
        let mut kept: Vec<Candidate> = Vec::new();
        for item in items {
            if !kept
                .iter()
                .any(|parent| item.path.starts_with(&parent.path))
            {
                kept.push(item);
            }
        }
        kept
    }

    pub(crate) fn path_action(&mut self, action: PathAction) {
        match action {
            PathAction::Finder(path) => self.reveal_paths(&[path]),
            PathAction::Clean(path) => self.request_clean(self.clean_candidates_for(&[path])),
            PathAction::Trash(path) => self.request_trash(&[path]),
        }
    }

    pub(crate) fn reveal_paths(&mut self, paths: &[PathBuf]) {
        self.action_message = Some(match reveal(paths) {
            Ok(()) => format!(
                "Showing {} item(s) in {}.",
                paths.len(),
                crate::platform::file_manager()
            ),
            Err(error) => format!("Could not open file manager: {error}"),
        });
    }

    pub(crate) fn request_clean(&mut self, candidates: Vec<Candidate>) {
        if self.apply_rx.is_some() || self.disk_actions.busy() {
            self.action_message = Some("A cleanup is already running.".into());
            return;
        }
        let candidates: Vec<_> = candidates.into_iter().filter(can_clean).collect();
        if candidates.is_empty() {
            self.action_message = Some(format!(
                "No cleanable generated files selected. Inspect-only data requires an explicit move to the {}; blockers are shown in Safety.",
                crate::platform::trash_name()
            ));
            return;
        }
        self.disk_actions.pending = Some(Pending::Clean(candidates));
    }

    pub(crate) fn request_trash(&mut self, paths: &[PathBuf]) {
        if self.apply_rx.is_some() || self.disk_actions.busy() {
            self.action_message = Some("A cleanup is already running.".into());
            return;
        }
        let mut sorted = paths.to_vec();
        sorted.sort_by_key(|path| path.components().count());
        let mut targets: Vec<TrashTarget> = Vec::new();
        for path in sorted {
            if targets.iter().any(|target| path.starts_with(&target.path)) {
                continue;
            }
            // Manual, recoverable Trash has its own path and live-process checks.
            // A project's Git state only governs generated permanent cleanup.
            match prepare_trash(&path, &self.locations.home) {
                Ok(target) => targets.push(target),
                Err(error) => {
                    self.action_message =
                        Some(format!("{}: {error}", crate::format::short_path(&path)));
                    return;
                }
            }
        }
        if !targets.is_empty() {
            let sizes = Sizes::measure(targets.iter().map(|item| item.path.clone()).collect());
            self.disk_actions.pending = Some(Pending::Trash(targets, sizes));
        }
    }

    pub(crate) fn disk_dialog(&mut self, ctx: &egui::Context) {
        let Some(pending) = &mut self.disk_actions.pending else {
            return;
        };
        let (dialog, measuring) = pending.dialog();
        if measuring {
            ctx.request_repaint_after(std::time::Duration::from_millis(80));
        }
        let outcome = dialog::show(ctx, &dialog);
        let confirm = matches!(outcome, Outcome::Confirm);
        if matches!(outcome, Outcome::Cancel) {
            self.disk_actions.pending = None;
        }
        if confirm && let Some(pending) = self.disk_actions.pending.take() {
            let processes = self.snapshot.as_ref().map(|item| item.processes.clone());
            let Some(processes) = processes else {
                self.action_message =
                    Some("Process evidence is unavailable. Refresh and try again.".into());
                return;
            };
            match pending {
                Pending::Clean(items) => {
                    self.action_message = Some("Revalidating generated cleanup…".into());
                    self.apply_rx = Some(crate::scan_job::spawn_apply(items, processes));
                }
                Pending::Trash(items, _) => {
                    let (tx, rx) = crossbeam_channel::bounded(1);
                    let home = self.locations.home.clone();
                    self.disk_actions.trash_rx = Some(rx);
                    self.action_message = Some(format!(
                        "Moving selected items to the {}…",
                        crate::platform::trash_name()
                    ));
                    std::thread::spawn(move || {
                        let result = trash(&items, &home, &processes);
                        let _ = tx.send(result);
                    });
                }
            }
        }
    }

    pub(crate) fn poll_trash(&mut self) {
        let Some(rx) = &self.disk_actions.trash_rx else {
            return;
        };
        let Ok((removed, errors)) = rx.try_recv() else {
            return;
        };
        self.disk_actions.trash_rx = None;
        self.project_sizes.invalidate();
        self.review.retain(|row| {
            !removed
                .iter()
                .any(|path| row.candidate.path.starts_with(path))
        });
        self.project_cards
            .retain(|card| !removed.iter().any(|path| card.path.starts_with(path)));
        self.project_roots
            .retain(|root| !removed.iter().any(|path| root.starts_with(path)));
        self.selected_explorer.clear();
        self.selected_projects.clear();
        if let Some(report) = &mut self.inventory {
            remove_nodes(&mut report.tree, &removed);
        }
        // Keep AI rows on screen: drop only what moved, then re-measure in the background.
        for offer in self.ai_offers.iter_mut().flatten() {
            offer.entries.retain(|entry| {
                !removed
                    .iter()
                    .any(|path| entry.candidate.path.starts_with(path))
            });
        }
        self.run_ai_listing();
        self.action_message = Some(format!(
            "Moved {} item(s) to the {}. {}",
            removed.len(),
            crate::platform::trash_name(),
            errors.join("\n")
        ));
    }
}
