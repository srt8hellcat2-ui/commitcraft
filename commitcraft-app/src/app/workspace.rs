use egui::{RichText, Ui};

use crate::{
    history_state::select_commit,
    jobs::Source,
    lfs_state::LfsState,
    panels::{diff::Command, history, status},
    theme,
};

use super::{CommitCraft, Dialog};

impl CommitCraft {
    pub(super) fn workspace(&mut self, ui: &mut Ui) {
        match &self.repo {
            Some(repo) => {
                let mut next = None;
                let mut history_response = history::Response::default();
                let width = ui.available_width();
                egui::Panel::left("history")
                    .default_size(width * 0.40)
                    .size_range(240.0..=width * 0.57)
                    .frame(theme::panel(theme::PANEL, 14))
                    .show_inside(ui, |ui| {
                        history_response = history::show(
                            ui,
                            repo,
                            &self.history_previews,
                            self.selection.as_ref(),
                            &mut self.search,
                            self.settings.thumbnail_size,
                        );
                    });
                if let Some((sha, modified)) = history_response.clicked {
                    next = Some(select_commit(self.selection.as_ref(), sha, modified, repo));
                }
                let height = (ui.available_height() * 0.42).max(155.0);
                let mut action = None;
                if !matches!(
                    self.selection.as_ref().map(|selection| &selection.source),
                    Some(Source::Compare(_))
                ) {
                    egui::Panel::top("status")
                        .default_size(height)
                        .size_range(130.0..=ui.available_height() - 120.0)
                        .resizable(true)
                        .frame(theme::panel(theme::PANEL, 14))
                        .show_inside(ui, |ui| {
                            let response = status::show(
                                ui,
                                repo,
                                &self.status_previews,
                                self.selection.as_ref(),
                                !self.busy,
                            );
                            next = response.select.or(next.take());
                            action = response.action;
                        });
                }
                let mut command = None;
                let panel_rect = ui.available_rect_before_wrap().intersect(ui.clip_rect());
                egui::CentralPanel::default()
                    .frame(theme::panel(theme::BASE, 14))
                    .show_inside(ui, |ui| {
                        if let (Some(inspector), Some(selection)) =
                            (&mut self.inspector, &self.selection)
                        {
                            command = inspector.show(
                                ui,
                                selection,
                                !self.busy
                                    && !self.exporting
                                    && !self.settings_open
                                    && self.dialog.is_none(),
                                &self.lfs,
                            );
                        } else {
                            theme::heading(ui, "File diff", None);
                            if let Some(error) = &self.diff_error {
                                ui.label(RichText::new(error).color(theme::RED));
                            } else if self.selection.is_some() {
                                ui.spinner();
                            } else {
                                theme::empty(
                                    ui,
                                    "Select a changed file or commit to see its diff.",
                                );
                            }
                        }
                    });
                match command {
                    Some(Command::Select(selection)) => next = Some(selection),
                    Some(Command::Restore(sha, path)) => {
                        self.dialog = Some(Dialog::Restore(sha, path))
                    }
                    Some(Command::Fetch(path, object)) => {
                        self.lfs = LfsState {
                            cancel: Some(self.jobs.fetch_lfs(repo.root.clone(), path, object)),
                            ..LfsState::default()
                        };
                        self.busy = true;
                    }
                    Some(Command::Export(filename)) => {
                        self.exporting = true;
                        crate::export::Export::request(
                            ui.ctx(),
                            repo.root.clone(),
                            filename,
                            panel_rect,
                        );
                    }
                    None => {}
                }
                if history_response.search_changed {
                    self.search_changed();
                }
                if next.is_some() && self.lfs.cancel.is_none() {
                    self.select(next);
                }
                if let Some(action) = action {
                    self.mutate(action);
                }
            }
            None => {
                egui::CentralPanel::default()
                    .frame(theme::panel(theme::BASE, 24))
                    .show_inside(ui, |ui| {
                        ui.vertical_centered(|ui| {
                            ui.add_space(ui.available_height() * 0.28);
                            theme::mark(ui, 39.0);
                            ui.label(RichText::new("Open a Git repository").size(28.0).strong());
                            ui.label(
                                RichText::new("Browse commits and compare changes to your files.")
                                    .color(theme::MUTED),
                            );
                            ui.add_space(12.0);
                            if ui
                                .add_enabled(
                                    !self.busy,
                                    egui::Button::new("Open repository…")
                                        .min_size(egui::vec2(170.0, 36.0)),
                                )
                                .clicked()
                            {
                                self.dialog = Some(Dialog::Open(String::new()));
                            }
                        });
                    });
            }
        }
    }
}
