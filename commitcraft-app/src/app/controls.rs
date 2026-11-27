use egui::{Context, Id, Key, Modifiers, Ui};

use crate::{
    history_state::{is_path_query, SEARCH_ID},
    jobs::{Action, Event, Selection, Source},
    panels::commit_bar::MESSAGE_ID,
    settings::{self, MODE_KEYS},
};

use super::CommitCraft;

impl CommitCraft {
    pub(super) fn search_changed(&mut self) {
        self.search.invalidate();
        let query = self.search.query.trim();
        if let Some(repo) = self.repo.as_ref().filter(|_| is_path_query(query)) {
            self.search.pending = true;
            let path = if cfg!(windows) {
                query.replace('\\', "/")
            } else {
                query.to_owned()
            };
            self.search.job = Some(self.jobs.search_path(
                repo.root.clone(),
                path,
                self.search.generation,
            ));
        }
    }

    pub(super) fn comparison_toolbar(&mut self, ui: &mut Ui) {
        if let Some(Selection {
            source: Source::Compare(pair),
            ..
        }) = self.selection.clone()
        {
            ui.horizontal(|ui| {
                if ui
                    .add_enabled(!self.busy, egui::Button::new("Compare selected"))
                    .clicked()
                {
                    self.select(Some(Selection {
                        source: Source::Compare(pair.clone()),
                        file: None,
                    }));
                }
                if ui
                    .add_enabled(!self.busy, egui::Button::new("Clear comparison"))
                    .clicked()
                {
                    self.select(Some(Selection {
                        source: Source::Commit(pair.after),
                        file: None,
                    }));
                }
            });
        }
    }

    pub(super) fn show_settings(&mut self, ctx: &Context) {
        if !self.settings_open {
            return;
        }
        let previous = self.settings;
        let terminal = settings::show(
            &mut self.settings,
            ctx,
            &mut self.settings_open,
            self.repo.is_some(),
            !self.busy,
        );
        if terminal {
            if let Some(repo) = &self.repo {
                let root = repo.root.clone();
                self.jobs.read(
                    move || Ok(commitcraft_core::terminal::open(&root)?),
                    Event::Terminal,
                );
            }
        }
        if self.settings != previous {
            let result = settings::save_default(&self.settings);
            if previous.history_depth != self.settings.history_depth && !self.busy {
                if let Some(repo) = &self.repo {
                    self.open(repo.root.clone());
                }
            } else if previous.thumbnail_size != self.settings.thumbnail_size {
                self.refresh_previews();
            }
            if let Err(error) = result {
                self.error(&error.into());
            }
        }
    }

    pub(super) fn shortcuts(&mut self, ctx: &Context) {
        if self.dialog.is_some() {
            return;
        }
        if ctx.input_mut(|input| input.consume_key(Modifiers::NONE, Key::Escape)) {
            if self.settings_open {
                self.settings_open = false;
            } else if self.lfs.cancel.is_none() {
                self.search.query.clear();
                self.search_changed();
                self.select(None);
                if let Some(id) = ctx.memory(|memory| memory.focused()) {
                    ctx.memory_mut(|memory| memory.surrender_focus(id));
                }
            }
            return;
        }
        if self.settings_open || self.repo.is_none() {
            return;
        }
        if ctx.input_mut(|input| input.consume_key(Modifiers::COMMAND, Key::F)) {
            ctx.memory_mut(|memory| memory.request_focus(Id::new(SEARCH_ID)));
            return;
        }
        let focused = ctx.memory(|memory| memory.focused());
        if focused.is_some_and(|id| egui::text_edit::TextEditState::load(ctx, id).is_some()) {
            return;
        }

        if let Some(inspector) = &mut self.inspector {
            for (key, mode) in MODE_KEYS {
                if ctx.input_mut(|input| input.consume_key(Modifiers::NONE, key)) {
                    inspector.set_mode(settings::diff_mode(mode));
                }
            }
        }
        if self.busy {
            return;
        }
        if ctx.input_mut(|input| input.consume_key(Modifiers::NONE, Key::C)) {
            ctx.input_mut(|input| {
                input.events.retain(|event| {
                !matches!(event, egui::Event::Text(text) if text.eq_ignore_ascii_case("c"))
            })
            });
            ctx.memory_mut(|memory| memory.request_focus(Id::new(MESSAGE_ID)));
        } else if ctx.input_mut(|input| input.consume_key(Modifiers::NONE, Key::P)) {
            self.mutate(Action::Push);
        } else if ctx.input_mut(|input| input.consume_key(Modifiers::NONE, Key::S)) {
            if let Some(Selection {
                source: Source::Unstaged,
                file: Some(path),
            }) = &self.selection
            {
                self.mutate(Action::Stage(path.clone()));
            }
        }
    }
}
