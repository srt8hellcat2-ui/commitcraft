use std::path::PathBuf;

use commitcraft_core::diff::{Diff, LineKind};
use commitcraft_creative::image_diff::{Frame, ImageDiff};
use egui::{ComboBox, RichText, TextureHandle, Ui};

use crate::{
    jobs::{Decoded, Detail, Selection, Source},
    theme,
};

pub struct Inspector {
    detail: Detail,
    before: Option<Texture>,
    after: Option<Texture>,
    viewer: ImageDiff,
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

impl Inspector {
    pub fn new(ctx: &egui::Context, mut detail: Detail) -> Self {
        let before = detail
            .before
            .take()
            .map(|image| Texture::upload(ctx, "before", image));
        let after = detail
            .after
            .take()
            .map(|image| Texture::upload(ctx, "after", image));
        Self {
            detail,
            before,
            after,
            viewer: ImageDiff::default(),
        }
    }

    pub fn show(&mut self, ui: &mut Ui, selection: &Selection) -> Option<Selection> {
        let mut next = None;
        ui.horizontal(|ui| {
            theme::heading(ui, "File diff", None);
            ui.separator();
            match &selection.source {
                Source::Staged => {
                    ui.label(RichText::new("Staged").color(theme::MUTED));
                }
                Source::Unstaged => {
                    ui.label(RichText::new("Unstaged").color(theme::MUTED));
                }
                Source::Commit(sha) => {
                    ui.label(
                        RichText::new(sha.chars().take(7).collect::<String>()).color(theme::MUTED),
                    )
                    .on_hover_text(sha);
                    if !self.detail.files.is_empty() {
                        next = file_menu(ui, &self.detail);
                    }
                }
            }
        });
        if !matches!(selection.source, Source::Commit(_)) {
            ui.label(self.detail.selected.to_string_lossy());
        }
        ui.add_space(5.0);
        match &self.detail.diff {
            Some(Diff::Image { .. }) => self.viewer.side_by_side(
                ui,
                Texture::as_frame(self.before.as_ref()),
                Texture::as_frame(self.after.as_ref()),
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
            }
            Some(Diff::Binary { old_size, new_size }) => {
                ui.label(RichText::new("Binary file changed").strong());
                ui.label(format!("{old_size} bytes → {new_size} bytes"));
            }
            None => theme::empty(ui, "This commit has no file changes."),
        }
        next.map(|file| Selection {
            source: selection.source.clone(),
            file: Some(file),
        })
    }
}

fn file_menu(ui: &mut Ui, detail: &Detail) -> Option<PathBuf> {
    let mut next = None;
    ComboBox::from_id_salt("commit-files")
        .selected_text(detail.selected.to_string_lossy())
        .width(ui.available_width().min(350.0))
        .show_ui(ui, |ui| {
            for file in &detail.files {
                let selected = *file == detail.selected;
                if ui
                    .selectable_label(selected, file.to_string_lossy())
                    .clicked()
                    && !selected
                {
                    next = Some(file.clone());
                }
            }
        });
    next
}
