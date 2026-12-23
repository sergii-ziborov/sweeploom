//! Project and installed-package checks, started explicitly from Watch.

use std::path::{Path, PathBuf};
use std::time::Duration;

use crossbeam_channel::{Receiver, TryRecvError, bounded};
use eframe::egui;
use sweeploom_osv::Report;

use crate::app::SweepLoomApp;
use crate::widgets;

#[path = "advisories_detail.rs"]
mod detail;
#[path = "advisories_explorer.rs"]
mod explorer;
#[path = "advisories_job.rs"]
mod job;
#[path = "advisories_packages.rs"]
mod packages;
#[path = "advisories_report.rs"]
mod report;
#[path = "advisories_rows.rs"]
mod result_rows;

#[derive(Clone, Copy, Default, PartialEq, Eq)]
enum Scope {
    #[default]
    Project,
    Installed,
}

type FolderResult = std::io::Result<Option<PathBuf>>;

/// Scope, results, and background jobs for Watch › Packages.
#[derive(Default)]
pub struct AdvisoryState {
    scope: Scope,
    folder: String,
    picker: Option<Receiver<FolderResult>>,
    discovery: Option<Receiver<Vec<PathBuf>>>,
    found_projects: Option<Vec<PathBuf>>,
    report: Option<Report>,
    explorer: explorer::ExplorerState,
    error: Option<String>,
    /// Present while a check runs.
    pub rx: Option<Receiver<Result<Report, String>>>,
}

/// Package advisories in the Watch header.
pub fn ui_advisories(app: &mut SweepLoomApp, ui: &mut egui::Ui) {
    if crate::edition::STORE {
        ui.label("The App Store edition does not query OSV.");
        return;
    }
    let state = &mut app.advisory;
    state.poll(ui.ctx());
    if state.scope == Scope::Project && app.project_roots.is_empty() && !app.watch.is_inert() {
        state.discover(
            &app.locations,
            app.current_project
                .as_ref()
                .map(|project| project.0.clone()),
        );
    }
    ui.heading("Dependency advisories");
    if widgets::fit::page_tier(ui.ctx()) != widgets::fit::Tier::Tight {
        widgets::caption(
            ui,
            "OSV checks exact package versions. Project paths, names and files stay local.",
        );
    }
    let busy = state.rx.is_some() || state.picker.is_some();
    ui.add_enabled_ui(!busy, |ui| {
        if widgets::segmented(
            ui,
            &mut state.scope,
            &[
                (Scope::Project, "Project"),
                (Scope::Installed, "Installed packages"),
            ],
        ) {
            state.reset_result();
        }
        if state.scope == Scope::Project {
            select_project(ui, state, &app.project_roots, &app.locations.home);
        }
        let ready = state.scope == Scope::Installed || !state.folder.trim().is_empty();
        if widgets::button(ui, "Scan with OSV", ready).clicked() {
            state.start(&app.locations);
        }
    });
    if state.rx.is_some() {
        ui.horizontal(|ui| {
            ui.spinner();
            ui.label("Reading dependency versions and checking OSV…");
        });
    }
    if let Some(error) = &state.error {
        ui.colored_label(ui.visuals().error_fg_color, error);
    }
    if let Some(report) = &state.report {
        report::show(
            ui,
            report,
            Path::new(state.folder.trim()),
            &mut state.explorer,
            state.scope == Scope::Installed,
        );
    } else if state.scope == Scope::Project && !busy && state.error.is_none() {
        widgets::caption(
            ui,
            "Choose a repository with a lockfile (Cargo.lock, package-lock.json, yarn.lock, pnpm-lock.yaml, poetry.lock, composer.lock, Gemfile.lock and others) or exact pins in requirements.txt, or a folder of repositories.",
        );
    }
}

fn select_project(ui: &mut egui::Ui, state: &mut AdvisoryState, roots: &[PathBuf], home: &Path) {
    let local = if roots.is_empty() {
        state.found_projects.take()
    } else {
        None
    };
    let options = local.as_deref().unwrap_or(roots);
    ui.horizontal(|ui| {
        if !options.is_empty() {
            egui::ComboBox::from_id_salt("osv-known-projects")
                .selected_text("Known projects")
                .width(140.0)
                .show_ui(ui, |ui| {
                    for path in options {
                        let label = path
                            .file_name()
                            .and_then(|name| name.to_str())
                            .unwrap_or("Project");
                        if ui
                            .selectable_label(Path::new(&state.folder) == path, label)
                            .on_hover_text(path.display().to_string())
                            .clicked()
                        {
                            state.select(path);
                        }
                    }
                });
        }
        if state.discovery.is_some() {
            ui.spinner().on_hover_text("Finding project folders");
        }
        if cfg!(any(windows, target_os = "macos")) && widgets::button(ui, "Browse…", true).clicked()
        {
            let start = (!state.folder.trim().is_empty()).then(|| Path::new(state.folder.trim()));
            state.picker =
                crate::edition::pick_folder_async("Choose a project to scan", start.or(Some(home)));
        }
        let field = egui::TextEdit::singleline(&mut state.folder)
            .hint_text("Project folder path")
            .desired_width(ui.available_width());
        if ui.add(field).changed() {
            state.reset_result();
        }
    });
    if roots.is_empty() {
        state.found_projects = local;
    }
}

impl AdvisoryState {
    fn discover(
        &mut self,
        locations: &sweeploom_platform::UserLocations,
        current: Option<PathBuf>,
    ) {
        if self.found_projects.is_some() || self.discovery.is_some() {
            return;
        }
        let (tx, rx) = bounded(1);
        let locations = locations.clone();
        if std::thread::Builder::new()
            .name("sweeploom-osv-projects".into())
            .spawn(move || {
                let projects =
                    crate::review_extra::project_roots(None, &locations, &[], current.as_deref());
                let _ = tx.send(projects);
            })
            .is_ok()
        {
            self.discovery = Some(rx);
        } else {
            self.found_projects = Some(Vec::new());
        }
    }

    fn reset_result(&mut self) {
        self.report = None;
        self.error = None;
    }

    fn select(&mut self, folder: &Path) {
        self.folder = folder.display().to_string();
        self.reset_result();
    }

    fn start(&mut self, locations: &sweeploom_platform::UserLocations) {
        self.reset_result();
        let locations = locations.clone();
        let home = locations.home.clone();
        let project = (self.scope == Scope::Project).then(|| PathBuf::from(self.folder.trim()));
        let (tx, rx) = bounded(1);
        let started = std::thread::Builder::new()
            .name("sweeploom-osv".into())
            .spawn(move || {
                let result = if let Some(folder) = project {
                    job::run(&folder, &locations)
                } else {
                    sweeploom_osv::check(&home)
                };
                let _ = tx.send(result);
            });
        match started {
            Ok(_) => self.rx = Some(rx),
            Err(_) => self.error = Some("Could not start the OSV check.".to_owned()),
        }
    }

    fn poll(&mut self, ctx: &egui::Context) {
        if let Some(discovery) = &self.discovery {
            match discovery.try_recv() {
                Ok(projects) => {
                    self.found_projects = Some(projects);
                    self.discovery = None;
                }
                Err(TryRecvError::Empty) => ctx.request_repaint_after(Duration::from_millis(250)),
                Err(TryRecvError::Disconnected) => {
                    self.found_projects = Some(Vec::new());
                    self.discovery = None;
                }
            }
        }
        if let Some(picker) = &self.picker {
            match picker.try_recv() {
                Ok(Ok(Some(path))) => {
                    self.select(&path);
                    self.picker = None;
                }
                Ok(Ok(None)) => self.picker = None,
                Ok(Err(error)) => {
                    self.error = Some(error.to_string());
                    self.picker = None;
                }
                Err(TryRecvError::Empty) => ctx.request_repaint_after(Duration::from_millis(200)),
                Err(TryRecvError::Disconnected) => self.picker = None,
            }
        }
        if let Some(rx) = &self.rx {
            match rx.try_recv() {
                Ok(Ok(report)) => {
                    self.report = Some(report);
                    self.rx = None;
                }
                Ok(Err(error)) => {
                    self.error = Some(format!("OSV check failed. {error}"));
                    self.rx = None;
                }
                Err(TryRecvError::Empty) => ctx.request_repaint_after(Duration::from_millis(200)),
                Err(TryRecvError::Disconnected) => {
                    self.error = Some("The check stopped before it finished.".to_owned());
                    self.rx = None;
                }
            }
        }
    }
}
