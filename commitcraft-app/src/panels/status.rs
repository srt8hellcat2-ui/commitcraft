use std::{collections::HashMap, path::PathBuf};

use commitcraft_core::diff::is_image_path;
use egui::{vec2, Button, RichText, TextureHandle, Ui};

use crate::{
    jobs::{Action, Selection, Snapshot, Source},
    theme,
};

#[derive(Default)]
pub struct Response {
    pub select: Option<Selection>,
    pub action: Option<Action>,
}

pub fn show(
    ui: &mut Ui,
    snapshot: &Snapshot,
    previews: &HashMap<Selection, TextureHandle>,
    selected: Option<&Selection>,
    enabled: bool,
) -> Response {
    let mut result = Response::default();
    theme::heading(ui, "Working changes", None);
    ui.add_space(3.0);
    ui.columns(2, |columns| {
        for ((ui, paths), source) in columns
            .iter_mut()
            .zip([&snapshot.status.staged, &snapshot.status.unstaged])
            .zip([Source::Staged, Source::Unstaged])
        {
            let staged = source == Source::Staged;
            let label = if staged { "Staged" } else { "Unstaged" };
            ui.label(
                RichText::new(format!("{label}  {}", paths.len()))
                    .strong()
                    .color(theme::MUTED),
            );
            list(
                ui,
                paths,
                previews,
                selected,
                List {
                    staged,
                    enabled,
                    unborn: snapshot.unborn,
                },
                &mut result,
            );
        }
    });
    result
}

struct List {
    staged: bool,
    enabled: bool,
    unborn: bool,
}

fn list(
    ui: &mut Ui,
    paths: &[PathBuf],
    previews: &HashMap<Selection, TextureHandle>,
    selected: Option<&Selection>,
    list: List,
    result: &mut Response,
) {
    let source = if list.staged {
        Source::Staged
    } else {
        Source::Unstaged
    };
    egui::ScrollArea::vertical()
        .id_salt(&source)
        .auto_shrink([false; 2])
        .show(ui, |ui| {
            if paths.is_empty() {
                theme::empty(
                    ui,
                    if list.staged {
                        "No staged files"
                    } else {
                        "Working tree is clean"
                    },
                );
            }
            for path in paths {
                let file = Selection {
                    source: source.clone(),
                    file: Some(path.clone()),
                };
                ui.push_id(path, |ui| {
                    ui.horizontal(|ui| {
                        let mut checked = list.staged;
                        if ui
                            .add_enabled(list.enabled, egui::Checkbox::without_text(&mut checked))
                            .on_hover_text(if list.staged {
                                "Unstage file"
                            } else {
                                "Stage file"
                            })
                            .changed()
                        {
                            result.action = Some(if list.staged {
                                Action::Unstage(path.clone(), list.unborn)
                            } else {
                                Action::Stage(path.clone())
                            });
                        }
                        if let Some(preview) = previews.get(&file) {
                            ui.add(
                                egui::Image::from_texture(preview)
                                    .fit_to_exact_size(vec2(24.0, 24.0)),
                            );
                        } else {
                            let icon = if is_image_path(path) { "▧" } else { "▪" };
                            ui.label(RichText::new(icon).color(theme::MUTED))
                                .on_hover_text("File");
                        }
                        let response = ui.add(
                            Button::selectable(selected == Some(&file), path.to_string_lossy())
                                .min_size(vec2(0.0, 28.0))
                                .truncate(),
                        );
                        if response.clicked() {
                            result.select = Some(file);
                        }
                        response.on_hover_text(path.display().to_string());
                    });
                });
            }
        });
}
