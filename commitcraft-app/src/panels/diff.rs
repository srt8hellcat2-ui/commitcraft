use std::path::PathBuf;

use commitcraft_core::{
    diff::{Diff, LineKind},
    lfs::LfsMeta,
};
use commitcraft_creative::{
    image_diff::{DiffMode, Frame, ImageDiff},
    thumbnail::{filmstrip, FilmFrame},
};
use egui::{RichText, TextureHandle, Ui};

use crate::{
    jobs::{Decoded, Detail, Selection, Source},
    lfs_state::LfsState,
    theme,
};

pub struct Inspector {
    detail: Detail,
    before: Option<Texture>,
    after: Option<Texture>,
    viewer: ImageDiff,
    delta: Option<TextureHandle>,
    versions: Vec<FilmFrame>,
    #[cfg(feature = "video")]
    video: Option<Result<commitcraft_creative::video_diff::VideoDiff, String>>,
}

enum Texture {
    Image(TextureHandle),
    Unreadable,
}

impl Texture {
    fn upload(ctx: &egui::Context, label: &str, decoded: Decoded) -> Self {
        match decoded {
            Decoded::Image(image) => {
                Self::Image(ctx.load_texture(label, image, egui::TextureOptions::LINEAR))
            }
            Decoded::Unreadable => Self::Unreadable,
        }
    }

    fn as_frame(texture: Option<&Self>) -> Frame<'_> {
        match texture {
            Some(Self::Image(handle)) => Frame::Image(handle),
            Some(Self::Unreadable) => Frame::Unreadable,
            None => Frame::Missing,
        }
    }
}

pub enum Command {
    Select(Selection),
    Restore(String, PathBuf),
    Fetch(PathBuf, LfsMeta),
    Export(String),
}

impl Inspector {
    pub fn new(ctx: &egui::Context, mut detail: Detail, default_mode: DiffMode) -> Self {
        let before = detail
            .before
            .take()
            .map(|image| Texture::upload(ctx, "before", image));
        let after = detail
            .after
            .take()
            .map(|image| Texture::upload(ctx, "after", image));
        let delta = detail
            .delta
            .take()
            .map(|image| ctx.load_texture("pixel difference", image, egui::TextureOptions::LINEAR));
        let versions = std::mem::take(&mut detail.versions)
            .into_iter()
            .map(|version| {
                let date = time::OffsetDateTime::from_unix_timestamp(version.date)
                    .ok()
                    .and_then(|date| {
                        date.format(time::macros::format_description!("[year]-[month]-[day]"))
                            .ok()
                    })
                    .unwrap_or_default();
                FilmFrame {
                    sha: version.sha,
                    date,
                    thumbnail: version.image.map(|image| {
                        ctx.load_texture("image version", image, egui::TextureOptions::LINEAR)
                    }),
                }
            })
            .collect();
        let mut viewer = ImageDiff::default();
        viewer.mode = default_mode;
        #[cfg(feature = "video")]
        let video = detail.video.take().map(|result| {
            viewer.mode = DiffMode::Video;
            result.map(|samples| commitcraft_creative::video_diff::VideoDiff::new(ctx, samples))
        });
        Self {
            detail,
            #[cfg(feature = "video")]
            video,
            delta,
            versions,
            before,
            after,
            viewer,
        }
    }

    pub fn show(
        &mut self,
        ui: &mut Ui,
        selection: &Selection,
        enabled: bool,
        lfs: &LfsState,
    ) -> Option<Command> {
        let mut command = None;
        ui.horizontal_wrapped(|ui| {
            let comparing = matches!(selection.source, Source::Compare(_));
            theme::heading(ui, if comparing { "Compare" } else { "File diff" }, None);
            ui.separator();
            let label = match &selection.source {
                Source::Staged => "Staged".into(),
                Source::Unstaged => "Unstaged".into(),
                Source::Commit(sha) => short(sha),
                Source::Compare(pair) => {
                    format!("{} to {}", short(&pair.before), short(&pair.after))
                }
            };
            ui.label(RichText::new(label).color(theme::MUTED));
            if self.detail.diff.is_some()
                && ui
                    .add_enabled(enabled, egui::Button::new("Export"))
                    .clicked()
            {
                let name = self
                    .detail
                    .selected
                    .file_stem()
                    .unwrap_or_default()
                    .to_string_lossy();
                command = Some(Command::Export(format!("{name}-diff.png")));
            }
        });
        let sha = match &selection.source {
            Source::Commit(sha) => Some(sha.as_str()),
            _ => None,
        };
        ui.horizontal_wrapped(|ui| {
            self.mode_selector(ui);
            if let Some(sha) = sha.filter(|_| self.detail.diff.is_some()) {
                if ui
                    .add_enabled(enabled, egui::Button::new("Restore this version"))
                    .clicked()
                {
                    command = Some(Command::Restore(sha.into(), self.detail.selected.clone()));
                }
            }
        });
        if !self.detail.files.is_empty() {
            let width = (ui.available_width() * 0.24).clamp(94.0, 160.0);
            let response = egui::Panel::left("diff-files")
                .exact_size(width)
                .show_inside(ui, |ui| {
                    ui.strong("Files");
                    egui::ScrollArea::vertical()
                        .id_salt("diff-file-list")
                        .show(ui, |ui| {
                            self.detail.files.iter().find_map(|file| {
                                let button = egui::Button::selectable(
                                    *file == self.detail.selected,
                                    file.to_string_lossy(),
                                )
                                .truncate();
                                (ui.add(button)
                                    .on_hover_text(file.display().to_string())
                                    .clicked()
                                    && *file != self.detail.selected)
                                    .then(|| file.clone())
                            })
                        })
                        .inner
                });
            if let Some(file) = response.inner {
                return Some(Command::Select(Selection {
                    source: selection.source.clone(),
                    file: Some(file),
                }));
            }
        }
        if self.detail.diff.is_some() {
            ui.add(egui::Label::new(self.detail.selected.to_string_lossy()).truncate())
                .on_hover_text(self.detail.selected.display().to_string());
        }
        self.show_content(ui, selection, enabled, lfs, sha)
            .or(command)
    }

    pub fn set_mode(&mut self, mode: DiffMode) {
        if matches!(self.detail.diff, Some(Diff::Image { .. })) {
            self.viewer.mode = mode;
        }
    }

    fn show_content(
        &mut self,
        ui: &mut Ui,
        selection: &Selection,
        enabled: bool,
        lfs: &LfsState,
        sha: Option<&str>,
    ) -> Option<Command> {
        let mut command = None;
        if !self.versions.is_empty() {
            if let Some(sha) = filmstrip(ui, &self.versions, sha) {
                return Some(Command::Select(Selection {
                    source: Source::Commit(sha),
                    file: Some(self.detail.selected.clone()),
                }));
            }
        }
        self.project_metadata(ui);
        ui.add_space(4.0);
        #[cfg(feature = "video")]
        if self.viewer.mode == DiffMode::Video {
            if let Some(video) = &mut self.video {
                match video {
                    Ok(video) => video.show(ui),
                    Err(error) => {
                        ui.label(RichText::new(error.as_str()).color(theme::RED));
                    }
                }
                return command;
            }
        }
        match &self.detail.diff {
            Some(Diff::Image { .. }) => self.viewer.show(
                ui,
                Texture::as_frame(self.before.as_ref()),
                Texture::as_frame(self.after.as_ref()),
                self.delta.as_ref(),
            ),
            Some(Diff::Text { hunks, .. }) if hunks.is_empty() => {
                theme::empty(ui, "No text content changed.");
            }
            Some(Diff::Text { hunks, .. }) => {
                egui::ScrollArea::both().show(ui, |ui| {
                    ui.spacing_mut().item_spacing.y = 1.0;
                    for hunk in hunks {
                        ui.label(
                            RichText::new(hunk.header.trim_end())
                                .monospace()
                                .color(theme::ACCENT),
                        );
                        for (kind, line) in &hunk.lines {
                            let (prefix, color) = match kind {
                                LineKind::Insert => ('+', theme::GREEN),
                                LineKind::Delete => ('-', theme::RED),
                                LineKind::Equal => (' ', theme::MUTED),
                            };
                            ui.add(
                                egui::Label::new(
                                    RichText::new(format!(
                                        "{prefix}{}",
                                        line.trim_end_matches(['\r', '\n'])
                                    ))
                                    .monospace()
                                    .color(color),
                                )
                                .wrap_mode(egui::TextWrapMode::Extend),
                            );
                        }
                    }
                });
            }
            Some(Diff::LfsPointer { oid, size }) => {
                ui.label(
                    RichText::new("LARGE FILE · GIT LFS")
                        .strong()
                        .color(theme::ACCENT),
                );
                ui.label(format!("{size} bytes"));
                ui.label(format!("SHA-256  {oid}"));
                if lfs.cancel.is_none()
                    && ui
                        .add_enabled(enabled, egui::Button::new("Download LFS object"))
                        .clicked()
                {
                    command = Some(Command::Fetch(
                        self.detail.selected.clone(),
                        LfsMeta {
                            oid: oid.clone(),
                            size: *size,
                        },
                    ));
                }
                lfs.show(ui);
            }
            Some(Diff::Binary { old_size, new_size }) => {
                ui.label(RichText::new("Binary file changed").strong());
                ui.label(format!("{old_size} bytes → {new_size} bytes"));
            }
            None => theme::empty(
                ui,
                if matches!(selection.source, Source::Compare(_)) {
                    "These commits have identical trees."
                } else {
                    "This commit has no file changes."
                },
            ),
        }
        command
    }
    fn mode_selector(&mut self, ui: &mut Ui) {
        let image = matches!(self.detail.diff, Some(Diff::Image { .. }));
        #[cfg(feature = "video")]
        let video = self.video.is_some();
        #[cfg(not(feature = "video"))]
        let video = false;
        if image || video {
            egui::Frame::new()
                .fill(theme::PANEL)
                .inner_margin(2)
                .show(ui, |ui| {
                    ui.horizontal(|ui| {
                        ui.spacing_mut().item_spacing.x = 2.0;
                        for (mode, label) in DiffMode::ALL {
                            if ui
                                .add_enabled(
                                    image,
                                    egui::Button::selectable(self.viewer.mode == mode, label),
                                )
                                .clicked()
                            {
                                self.viewer.mode = mode;
                            }
                        }
                        #[cfg(feature = "video")]
                        if ui
                            .add_enabled(
                                video,
                                egui::Button::selectable(
                                    self.viewer.mode == DiffMode::Video,
                                    "Video",
                                ),
                            )
                            .clicked()
                        {
                            self.viewer.mode = DiffMode::Video;
                        }
                    });
                });
        }
    }

    fn project_metadata(&self, ui: &mut Ui) {
        if self.detail.projects.is_empty() {
            return;
        }
        egui::CollapsingHeader::new("Project metadata").show(ui, |ui| {
            egui::ScrollArea::vertical()
                .max_height(135.0)
                .id_salt("craft-metadata")
                .show(ui, |ui| {
                    for (path, meta) in &self.detail.projects {
                        ui.strong(&meta.name)
                            .on_hover_text(path.display().to_string());
                        for prompt in &meta.prompts {
                            ui.label(format!("Prompt · {prompt}"));
                        }
                        if !meta.models.is_empty() {
                            ui.label(format!("Models · {}", meta.models.join(", ")));
                        }
                        if !meta.seeds.is_empty() {
                            ui.label(format!(
                                "Seeds · {}",
                                meta.seeds
                                    .iter()
                                    .map(u64::to_string)
                                    .collect::<Vec<_>>()
                                    .join(", ")
                            ));
                        }
                        if !meta.steps.is_empty() {
                            ui.label(format!(
                                "Steps · {}",
                                meta.steps
                                    .iter()
                                    .map(u32::to_string)
                                    .collect::<Vec<_>>()
                                    .join(", ")
                            ));
                        }
                    }
                });
        });
    }
}

fn short(sha: &str) -> String {
    sha.chars().take(7).collect()
}
