use std::{collections::HashMap, path::PathBuf};

mod controls;
mod workspace;

use anyhow::Result;
use egui::{Align2, Context, RichText, TextureHandle, Ui};

use crate::{
    export::Export,
    history_state::Search,
    jobs::{Action, Detail, Event, JobRunner, Previews, Selection, Snapshot, Source},
    lfs_state::LfsState,
    panels::{
        branches::{self, Toolbar},
        commit_bar,
        diff::Inspector,
    },
    settings::Settings,
    theme,
};

enum Dialog {
    Open(String),
    Create(String),
    Delete(String),
    Restore(String, PathBuf),
}

pub struct CommitCraft {
    jobs: JobRunner,
    repo: Option<Snapshot>,
    selection: Option<Selection>,
    inspector: Option<Inspector>,
    variations: HashMap<String, TextureHandle>,
    lfs: LfsState,
    dialog: Option<Dialog>,
    history_previews: HashMap<String, TextureHandle>,
    status_previews: HashMap<Selection, TextureHandle>,
    repo_generation: u64,
    selection_generation: u64,
    busy: bool,
    message: String,
    notice: Option<(String, bool)>,
    diff_error: Option<String>,
    settings: Settings,
    settings_open: bool,
    search: Search,
    exporting: bool,
}

impl CommitCraft {
    pub fn new(ctx: &Context, path: Option<PathBuf>) -> Result<Self> {
        theme::apply(ctx);
        let mut app = Self {
            jobs: JobRunner::new(ctx.clone())?,
            repo: None,
            selection: None,
            inspector: None,
            variations: HashMap::new(),
            lfs: LfsState::default(),
            dialog: None,
            history_previews: HashMap::new(),
            status_previews: HashMap::new(),
            repo_generation: 0,
            selection_generation: 0,
            busy: false,
            message: String::new(),
            notice: None,
            diff_error: None,
            settings: crate::settings::load_default(),
            settings_open: false,
            search: Search::default(),
            exporting: false,
        };
        if let Some(path) = path {
            app.open(path);
        }
        Ok(app)
    }

    fn open(&mut self, path: PathBuf) {
        self.busy = true;
        self.notice = None;
        let depth = self.settings.history_depth;
        self.jobs.read(
            move || Snapshot::load(&path, depth),
            |result| Event::Repository(Box::new(result)),
        );
    }

    fn mutate(&mut self, action: Action) {
        if let Some(repo) = &self.repo {
            self.busy = true;
            self.notice = None;
            self.jobs
                .mutate(repo.root.clone(), action, self.settings.history_depth);
        }
    }

    fn select(&mut self, selection: Option<Selection>) {
        self.selection_generation += 1;
        self.lfs.result = None;
        self.inspector = None;
        self.diff_error = None;
        if let (Some(repo), Some(selection)) = (&self.repo, selection.clone()) {
            let root = repo.root.clone();
            let generation = self.selection_generation;
            let settings = self.settings;
            self.jobs.read(
                move || {
                    Detail::load(
                        &root,
                        selection,
                        settings.history_depth,
                        settings.thumbnail_size,
                    )
                },
                move |result| Event::Selection(generation, Box::new(result)),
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
                    Source::Compare(pair) => [&pair.before, &pair.after]
                        .iter()
                        .all(|sha| snapshot.commits.iter().any(|commit| &commit.sha == *sha)),
                })
        } else {
            self.message.clear();
            self.search.query.clear();
            None
        };
        self.repo = Some(snapshot);
        self.refresh_previews();
        self.search_changed();
        self.select(selection);
    }

    fn refresh_previews(&mut self) {
        let Some(snapshot) = self.repo.as_ref() else {
            return;
        };
        self.repo_generation += 1;
        self.history_previews.clear();
        self.status_previews.clear();
        self.variations.clear();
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
        let size = self.settings.thumbnail_size;
        self.jobs.read(
            move || Previews::load(&root, commits, status, size),
            move |result| Event::Preview(generation, result),
        );
    }

    fn error(&mut self, error: &anyhow::Error) {
        self.notice = Some((format!("{error:#}"), true));
    }

    fn toolbar(&mut self, ui: &mut Ui) {
        let Some(command) = branches::show(ui, self.repo.as_ref(), &self.variations, !self.busy)
        else {
            return;
        };
        match command {
            Toolbar::Settings => self.settings_open = true,
            Toolbar::Open => self.dialog = Some(Dialog::Open(String::new())),
            Toolbar::Refresh => {
                if let Some(repo) = &self.repo {
                    self.open(repo.root.clone());
                }
            }
            Toolbar::Create(name) => self.dialog = Some(Dialog::Create(name)),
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
            Dialog::Create(_) => ("New variation", "Create variation"),
            Dialog::Delete(_) => ("Delete local variation", "Delete variation"),
            Dialog::Restore(..) => ("Restore this version", "Restore"),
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
                    Dialog::Create(name) => input(ui, "Variation name", "feature/preview", name),
                    Dialog::Restore(_, path) => {
                        ui.label(format!(
                            "Replace and stage {}? This overwrites local changes to the file.",
                            path.display()
                        ));
                        (true, false)
                    }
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
                Some(Dialog::Restore(sha, path)) => self.mutate(Action::Restore(sha, path)),
                None => {}
            }
        } else if cancel || !open || ctx.input(|input| input.key_pressed(egui::Key::Escape)) {
            self.dialog = None;
        }
    }
}

impl eframe::App for CommitCraft {
    fn logic(&mut self, ctx: &Context, _frame: &mut eframe::Frame) {
        if let Some((export, image)) = Export::capture(ctx) {
            self.jobs.read(move || export.save(&image), Event::Export);
        }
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
                    self.variations = upload(ctx, previews.variations);
                }
                Event::Search(generation, result) if generation == self.search.generation => {
                    self.search.pending = false;
                    match result {
                        Ok(paths) => self.search.paths = Some(paths),
                        Err(error) => self.search.error = Some(format!("{error:#}")),
                    }
                }
                Event::Export(result) => {
                    self.exporting = false;
                    match result {
                        Ok(Some(path)) => {
                            self.notice = Some((format!("Saved {}", path.display()), false))
                        }
                        Ok(None) => {}
                        Err(error) => self.error(&error),
                    }
                }
                Event::Terminal(Err(error)) => self.error(&error),
                Event::LfsProgress(progress) => self.lfs.progress = Some(progress),
                Event::LfsFinished(result) => {
                    self.lfs.finish(result);
                    self.busy = false;
                }
                Event::Selection(generation, result) if generation == self.selection_generation => {
                    match *result {
                        Ok(detail) => {
                            self.inspector = Some(Inspector::new(
                                ctx,
                                detail,
                                crate::settings::diff_mode(self.settings.diff_mode),
                            ))
                        }
                        Err(error) => self.diff_error = Some(format!("{error:#}")),
                    }
                }
                _ => {}
            }
        }
    }

    fn ui(&mut self, ui: &mut Ui, _frame: &mut eframe::Frame) {
        let ctx = ui.ctx().clone();
        self.shortcuts(&ctx);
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
        if matches!(
            self.selection.as_ref().map(|selection| &selection.source),
            Some(Source::Compare(_))
        ) {
            egui::Panel::top("compare-toolbar")
                .frame(theme::panel(theme::PANEL, 8))
                .show_inside(ui, |ui| self.comparison_toolbar(ui));
        }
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
        self.show_settings(&ctx);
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
