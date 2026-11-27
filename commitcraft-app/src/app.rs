use std::{collections::HashMap, path::PathBuf};

use anyhow::Result;
use egui::{Align2, Context, RichText, TextureHandle, Ui};

use crate::{
    jobs::{Action, Detail, Event, JobRunner, Previews, Selection, Snapshot, Source},
    panels::{
        branches::{self, Toolbar},
        commit_bar,
        diff::Inspector,
        history, status,
    },
    theme,
};

enum Dialog {
    Open(String),
    Create(String),
    Delete(String),
}

pub struct CommitCraft {
    jobs: JobRunner,
    repo: Option<Snapshot>,
    selection: Option<Selection>,
    inspector: Option<Inspector>,
    dialog: Option<Dialog>,
    history_previews: HashMap<String, TextureHandle>,
    status_previews: HashMap<Selection, TextureHandle>,
    repo_generation: u64,
    selection_generation: u64,
    busy: bool,
    message: String,
    notice: Option<(String, bool)>,
    diff_error: Option<String>,
}

impl CommitCraft {
    pub fn new(ctx: &Context, path: Option<PathBuf>) -> Result<Self> {
        theme::apply(ctx);
        let mut app = Self {
            jobs: JobRunner::new(ctx.clone())?,
            repo: None,
            selection: None,
            inspector: None,
            dialog: None,
            history_previews: HashMap::new(),
            status_previews: HashMap::new(),
            repo_generation: 0,
            selection_generation: 0,
            busy: false,
            message: String::new(),
            notice: None,
            diff_error: None,
        };
        if let Some(path) = path {
            app.open(path);
        }
        Ok(app)
    }

    fn open(&mut self, path: PathBuf) {
        self.busy = true;
        self.notice = None;
        self.jobs.read(
            move || Snapshot::load(&path),
            |result| Event::Repository(Box::new(result)),
        );
    }

    fn mutate(&mut self, action: Action) {
        if let Some(repo) = &self.repo {
            self.busy = true;
            self.notice = None;
            self.jobs.mutate(repo.root.clone(), action);
        }
    }

    fn select(&mut self, selection: Option<Selection>) {
        self.selection_generation += 1;
        self.inspector = None;
        self.diff_error = None;
        if let (Some(repo), Some(selection)) = (&self.repo, selection.clone()) {
            let root = repo.root.clone();
            let generation = self.selection_generation;
            self.jobs.read(
                move || Detail::load(&root, selection),
                move |result| Event::Selection(generation, result),
            );
        }
        self.selection = selection;
    }

    fn apply_snapshot(&mut self, snapshot: Snapshot, preserve_selection: bool) {
        let selection = if preserve_selection {
            self.selection
                .take()
                .filter(|selection| match &selection.source {
                    Source::Staged => selection
                        .file
                        .as_ref()
                        .is_some_and(|path| snapshot.status.staged.contains(path)),
                    Source::Unstaged => selection
                        .file
                        .as_ref()
                        .is_some_and(|path| snapshot.status.unstaged.contains(path)),
                    Source::Commit(sha) => snapshot.commits.iter().any(|commit| &commit.sha == sha),
                })
        } else {
            self.message.clear();
            None
        };
        self.repo_generation += 1;
        self.history_previews.clear();
        self.status_previews.clear();
        let generation = self.repo_generation;
        let root = snapshot.root.clone();
        let commits = snapshot
            .commits
            .iter()
            .map(|commit| commit.sha.clone())
            .collect();
        let status = commitcraft_core::repo::Status {
            staged: snapshot.status.staged.clone(),
            unstaged: snapshot.status.unstaged.clone(),
        };
        self.jobs.read(
            move || Previews::load(&root, commits, status),
            move |result| Event::Preview(generation, result),
        );
        self.repo = Some(snapshot);
        self.select(selection);
    }

    fn error(&mut self, error: &anyhow::Error) {
        self.notice = Some((format!("{error:#}"), true));
    }

    fn toolbar(&mut self, ui: &mut Ui) {
        let Some(command) = branches::show(ui, self.repo.as_ref(), !self.busy) else {
            return;
        };
        match command {
            Toolbar::Open => self.dialog = Some(Dialog::Open(String::new())),
            Toolbar::Refresh => {
                if let Some(repo) = &self.repo {
                    self.open(repo.root.clone());
                }
            }
            Toolbar::Create => self.dialog = Some(Dialog::Create(String::new())),
            Toolbar::Delete(branch) => self.dialog = Some(Dialog::Delete(branch)),
            Toolbar::Git(action) => self.mutate(action),
        }
    }

    fn show_dialog(&mut self, ctx: &Context) {
        let Some(dialog) = self.dialog.as_mut() else {
            return;
        };
        let (title, button) = match dialog {
            Dialog::Open(_) => ("Open repository", "Open"),
            Dialog::Create(_) => ("Create a branch", "Create branch"),
            Dialog::Delete(_) => ("Delete local branch", "Delete branch"),
        };
        let mut open = true;
        let mut submit = false;
        let mut cancel = false;
        egui::Window::new(title)
            .collapsible(false)
            .resizable(false)
            .open(&mut open)
            .anchor(Align2::CENTER_CENTER, egui::Vec2::ZERO)
            .show(ctx, |ui| {
                let (valid, enter) = match dialog {
                    Dialog::Open(path) => {
                        input(ui, "Repository folder", "Path to a Git working tree", path)
                    }
                    Dialog::Create(name) => input(ui, "Branch name", "feature/preview", name),
                    Dialog::Delete(name) => {
                        ui.label(format!("Delete the local branch {name}?"));
                        (true, false)
                    }
                };
                ui.horizontal(|ui| {
                    cancel = ui.button("Cancel").clicked();
                    submit = ui.add_enabled(valid, egui::Button::new(button)).clicked()
                        || (valid && enter);
                });
            });

        if submit {
            match self.dialog.take() {
                Some(Dialog::Open(path)) => self.open(PathBuf::from(path.trim())),
                Some(Dialog::Create(name)) => self.mutate(Action::Create(name.trim().to_owned())),
                Some(Dialog::Delete(name)) => self.mutate(Action::Delete(name)),
                None => {}
            }
        } else if cancel || !open || ctx.input(|input| input.key_pressed(egui::Key::Escape)) {
            self.dialog = None;
        }
    }

    fn workspace(&mut self, ui: &mut Ui) {
        match &self.repo {
            Some(repo) => {
                let mut next = None;
                let width = ui.available_width();
                egui::Panel::left("history")
                    .default_size(width * 0.40)
                    .size_range(240.0..=width * 0.57)
                    .frame(theme::panel(theme::PANEL, 14))
                    .show_inside(ui, |ui| {
                        next = history::show(
                            ui,
                            repo,
                            &self.history_previews,
                            self.selection.as_ref(),
                        );
                    });
                let height = (ui.available_height() * 0.42).max(155.0);
                let mut action = None;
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
                egui::CentralPanel::default()
                    .frame(theme::panel(theme::BASE, 14))
                    .show_inside(ui, |ui| {
                        if let (Some(inspector), Some(selection)) =
                            (&mut self.inspector, &self.selection)
                        {
                            next = inspector.show(ui, selection).or(next.take());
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
                if next.is_some() {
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

impl eframe::App for CommitCraft {
    fn logic(&mut self, ctx: &Context, _frame: &mut eframe::Frame) {
        while let Some(event) = self.jobs.poll() {
            match event {
                Event::Repository(result) => {
                    self.busy = false;
                    match *result {
                        Ok(repo) => {
                            let same = self
                                .repo
                                .as_ref()
                                .is_some_and(|current| current.root == repo.root);
                            self.apply_snapshot(repo, same);
                        }
                        Err(error) => self.error(&error),
                    }
                }
                Event::Mutation(result) => {
                    self.busy = false;
                    match *result {
                        Ok(result) => {
                            match result.command {
                                Ok(()) => {
                                    if matches!(result.action, Action::Commit(_)) {
                                        self.message.clear();
                                    }
                                    self.notice = Some((result.action.label().into(), false));
                                }
                                Err(error) => self.error(&error),
                            }
                            match result.snapshot {
                                Ok(repo) => self.apply_snapshot(repo, true),
                                Err(error) => {
                                    if let Some((message, true)) = &mut self.notice {
                                        message.push_str(&format!("\nRefresh failed: {error:#}"));
                                    } else {
                                        self.error(&error);
                                    }
                                }
                            }
                        }
                        Err(error) => self.error(&error),
                    }
                }
                Event::Preview(generation, Ok(previews)) if generation == self.repo_generation => {
                    self.history_previews = upload(ctx, previews.history);
                    self.status_previews = upload(ctx, previews.status);
                }
                Event::Selection(generation, result) if generation == self.selection_generation => {
                    match result {
                        Ok(detail) => self.inspector = Some(Inspector::new(ctx, detail)),
                        Err(error) => self.diff_error = Some(format!("{error:#}")),
                    }
                }
                _ => {}
            }
        }
    }

    fn ui(&mut self, ui: &mut Ui, _frame: &mut eframe::Frame) {
        let ctx = ui.ctx().clone();
        if !self.busy {
            if let Some(path) = ctx.input(|input| {
                input
                    .raw
                    .dropped_files
                    .first()
                    .and_then(|file| file.path.clone())
            }) {
                self.open(path);
            }
        }
        egui::Panel::top("toolbar")
            .frame(theme::panel(theme::PANEL, 12))
            .show_inside(ui, |ui| self.toolbar(ui));
        if self.busy || self.notice.is_some() {
            egui::Panel::bottom("notice")
                .frame(theme::panel(theme::INSET, 8))
                .show_inside(ui, |ui| {
                    ui.horizontal(|ui| {
                        if self.busy {
                            ui.spinner();
                            ui.label("Working…");
                        } else if let Some((message, error)) = &self.notice {
                            let dismiss = ui.small_button("Dismiss").clicked();
                            let color = if *error { theme::RED } else { theme::GREEN };
                            ui.add(
                                egui::Label::new(RichText::new(message).color(color)).truncate(),
                            )
                            .on_hover_text(message);
                            if dismiss {
                                self.notice = None;
                            }
                        }
                    });
                });
        }
        if let Some(repo) = &self.repo {
            let mut action = None;
            egui::Panel::bottom("commit")
                .frame(theme::panel(theme::PANEL, 12))
                .show_inside(ui, |ui| {
                    action = commit_bar::show(ui, repo, &mut self.message, !self.busy);
                });
            if let Some(action) = action {
                self.mutate(action);
            }
        }
        self.workspace(ui);
        self.show_dialog(&ctx);
    }
}

fn input(ui: &mut Ui, label: &str, hint: &str, value: &mut String) -> (bool, bool) {
    ui.label(label);
    let id = ui.make_persistent_id("dialog-input");
    let response = ui.add(
        egui::TextEdit::singleline(value)
            .id(id)
            .desired_width(360.0)
            .hint_text(hint),
    );
    if ui.memory(|memory| memory.focused().is_none()) && !response.lost_focus() {
        response.request_focus();
    }
    (
        !value.trim().is_empty(),
        response.lost_focus() && ui.input(|input| input.key_pressed(egui::Key::Enter)),
    )
}

fn upload<K: std::hash::Hash + Eq>(
    ctx: &Context,
    previews: HashMap<K, egui::ColorImage>,
) -> HashMap<K, TextureHandle> {
    previews
        .into_iter()
        .map(|(key, image)| {
            (
                key,
                ctx.load_texture("file preview", image, egui::TextureOptions::LINEAR),
            )
        })
        .collect()
}
