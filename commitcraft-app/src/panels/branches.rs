use egui::{Align, ComboBox, Layout, RichText, Ui};

use crate::{
    jobs::{Action, Snapshot},
    theme,
};

pub enum Toolbar {
    Open,
    Refresh,
    Create,
    Delete(String),
    Git(Action),
}

pub fn show(ui: &mut Ui, snapshot: Option<&Snapshot>, enabled: bool) -> Option<Toolbar> {
    let mut command = None;
    ui.horizontal_centered(|ui| {
        theme::mark(ui, 19.0);
        ui.label(RichText::new("CommitCraft").strong().size(19.0));
        ui.separator();
        if let Some(repo) = snapshot {
            let name = repo.root.file_name().map_or_else(
                || repo.root.display().to_string(),
                |name| name.to_string_lossy().into_owned(),
            );
            ui.label(RichText::new(name).strong())
                .on_hover_text(repo.root.display().to_string());
        }

        ui.with_layout(Layout::right_to_left(Align::Center), |ui| {
            ui.add_enabled_ui(enabled, |ui| {
                if ui.button("Open repository…").clicked() {
                    command = Some(Toolbar::Open);
                }
                if let Some(repo) = snapshot {
                    if ui.button("Refresh").clicked() {
                        command = Some(Toolbar::Refresh);
                    }
                    ui.separator();
                    if ui.button("New branch").clicked() {
                        command = Some(Toolbar::Create);
                    }
                    ui.menu_button("Delete branch", |ui| {
                        let mut available = false;
                        for branch in repo
                            .branches
                            .iter()
                            .filter(|branch| Some(*branch) != repo.current.as_ref())
                        {
                            available = true;
                            if ui.button(branch).clicked() {
                                command = Some(Toolbar::Delete(branch.clone()));
                                ui.close();
                            }
                        }
                        if !available {
                            ui.label("No inactive local branches");
                        }
                    });
                    ComboBox::from_id_salt("current-branch")
                        .selected_text(repo.current.as_deref().unwrap_or("Detached HEAD"))
                        .width(122.0)
                        .show_ui(ui, |ui| {
                            for branch in &repo.branches {
                                let current = Some(branch) == repo.current.as_ref();
                                if ui.selectable_label(current, branch).clicked() && !current {
                                    command = Some(Toolbar::Git(Action::Switch(branch.clone())));
                                }
                            }
                        });
                }
            });
        });
    });
    command
}
