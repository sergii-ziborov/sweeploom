//! Project choices grouped by their immediate parent folder.

use std::collections::BTreeMap;
use std::path::{Path, PathBuf};

use eframe::egui;

use crate::{theme, widgets};

#[derive(Debug, PartialEq, Eq)]
pub(super) struct Group<'a> {
    pub parent: &'a Path,
    pub projects: Vec<&'a PathBuf>,
}

pub(super) fn groups(paths: &[PathBuf]) -> Vec<Group<'_>> {
    let mut grouped: BTreeMap<&Path, Vec<&PathBuf>> = BTreeMap::new();
    for path in paths {
        let parent = path.parent().unwrap_or_else(|| Path::new(""));
        grouped.entry(parent).or_default().push(path);
    }
    grouped
        .into_iter()
        .map(|(parent, mut projects)| {
            projects.sort_by(|left, right| name(left).cmp(&name(right)).then(left.cmp(right)));
            Group { parent, projects }
        })
        .collect()
}

fn name(path: &Path) -> String {
    path.file_name()
        .map(|name| name.to_string_lossy().into_owned())
        .unwrap_or_else(|| "Project".to_owned())
}

fn parent_name(path: &Path) -> String {
    if path.as_os_str().is_empty() {
        "Other projects".to_owned()
    } else {
        path.file_name()
            .map(|name| name.to_string_lossy().into_owned())
            .unwrap_or_else(|| path.display().to_string())
    }
}

pub(super) fn show(ui: &mut egui::Ui, current: &Path, paths: &[PathBuf]) -> Option<PathBuf> {
    let mut selected = None;
    #[cfg(debug_assertions)]
    if ui.ctx().data(|data| {
        data.get_temp::<bool>(egui::Id::new("shot-open-project-menu"))
            .unwrap_or(false)
    }) {
        egui::Popup::open_id(
            ui.ctx(),
            ui.make_persistent_id(egui::Id::new("osv-known-projects"))
                .with("popup"),
        );
    }
    egui::ComboBox::from_id_salt("osv-known-projects")
        .selected_text("Known projects")
        .width(148.0)
        .height(420.0)
        .show_ui(ui, |ui| {
            ui.set_min_width(320.0);
            ui.set_max_width(440.0);
            for (index, group) in groups(paths).iter().enumerate() {
                if index > 0 {
                    ui.add_space(theme::SM);
                    ui.separator();
                    ui.add_space(theme::SM);
                }
                let title = parent_name(group.parent);
                ui.horizontal(|ui| {
                    ui.strong(&title);
                    widgets::caption(
                        ui,
                        format!(
                            "{} {}",
                            group.projects.len(),
                            if group.projects.len() == 1 {
                                "project"
                            } else {
                                "projects"
                            }
                        ),
                    );
                })
                .response
                .on_hover_text(group.parent.display().to_string());
                if !group.parent.as_os_str().is_empty() {
                    let path_label = egui::RichText::new(group.parent.display().to_string())
                        .small()
                        .color(theme::muted(ui));
                    ui.add(egui::Label::new(path_label).truncate())
                        .on_hover_text(group.parent.display().to_string());
                }
                ui.add_space(theme::XS);
                ui.indent(("osv-project-group", index), |ui| {
                    for path in &group.projects {
                        let response = ui
                            .selectable_label(current == path.as_path(), name(path))
                            .on_hover_text(path.display().to_string());
                        if response.clicked() {
                            selected = Some((*path).clone());
                            ui.close();
                        }
                    }
                });
            }
        });
    selected
}

#[cfg(test)]
mod tests {
    use super::*;

    fn names<'a>(group: &Group<'a>) -> Vec<&'a str> {
        group
            .projects
            .iter()
            .map(|path| {
                path.file_name()
                    .and_then(|name| name.to_str())
                    .expect("project name")
            })
            .collect()
    }

    #[test]
    fn related_projects_share_their_immediate_parent_group() {
        let parent = Path::new("/work/Vivatrics");
        let mut paths = [
            "bgp-speaker",
            "cisco-sdep-docs",
            "controller",
            "controller-rest-api",
            "controller-toolkit",
        ]
        .into_iter()
        .map(|name| parent.join(name))
        .collect::<Vec<_>>();
        paths.push(Path::new("/work/Other/sweeploom").to_path_buf());
        let grouped = groups(&paths);
        assert_eq!(grouped.len(), 2);
        let vivatrics = grouped
            .iter()
            .find(|group| group.parent == parent)
            .expect("Vivatrics group");
        assert_eq!(vivatrics.projects.len(), 5);
        assert_eq!(
            names(vivatrics),
            [
                "bgp-speaker",
                "cisco-sdep-docs",
                "controller",
                "controller-rest-api",
                "controller-toolkit"
            ]
        );
    }

    #[test]
    fn groups_and_project_names_have_a_deterministic_order() {
        let paths = vec![
            PathBuf::from("/work/Zulu/zeta"),
            PathBuf::from("/work/Vivatrics/controller-toolkit"),
            PathBuf::from("/work/Vivatrics/bgp-speaker"),
            PathBuf::from("/work/Alpha/alpha"),
        ];
        let grouped = groups(&paths);
        assert_eq!(
            grouped
                .iter()
                .map(|group| group.parent.display().to_string())
                .collect::<Vec<_>>(),
            ["/work/Alpha", "/work/Vivatrics", "/work/Zulu"]
        );
        assert_eq!(names(&grouped[1]), ["bgp-speaker", "controller-toolkit"]);
    }

    #[test]
    fn equal_parent_names_at_different_paths_stay_in_separate_groups() {
        let paths = vec![
            PathBuf::from("/one/Vivatrics/controller"),
            PathBuf::from("/two/Vivatrics/controller-rest-api"),
        ];
        let grouped = groups(&paths);
        assert_eq!(grouped.len(), 2);
        assert_eq!(grouped[0].parent, Path::new("/one/Vivatrics"));
        assert_eq!(grouped[1].parent, Path::new("/two/Vivatrics"));
    }
}
