use std::collections::HashMap;

use egui::{Align, ComboBox, Layout, RichText, Ui};

use crate::{
    jobs::{Action, Snapshot},
    theme,
};

pub enum Toolbar {
    Open,
    Refresh,
    Settings,
    Create(String),
    Delete(String),
    Git(Action),
}

pub fn show(
    ui: &mut Ui,
    snapshot: Option<&Snapshot>,
    previews: &HashMap<String, egui::TextureHandle>,
    enabled: bool,
) -> Option<Toolbar> {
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
            if ui.button("⚙").on_hover_text("Settings").clicked() {
                command = Some(Toolbar::Settings);
            }
            ui.add_enabled_ui(enabled, |ui| {
                if ui.button("Open repository…").clicked() {
                    command = Some(Toolbar::Open);
                }
                if let Some(repo) = snapshot {
                    if ui.button("Refresh").clicked() {
                        command = Some(Toolbar::Refresh);
                    }
                    ui.separator();
                    if ui.button("New variation").clicked() {
                        command = Some(Toolbar::Create(suggest_name(
                            repo.current.as_deref(),
                            &repo.branches,
                        )));
                    }
                    ui.menu_button("Delete variation", |ui| {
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
                            ui.label("No inactive variations");
                        }
                    });
                    let current = repo.current.as_deref().unwrap_or("Detached HEAD");
                    ComboBox::from_id_salt("current-variation")
                        .selected_text(RichText::new(current).color(branch_color(current)))
                        .width(102.0)
                        .show_ui(ui, |ui| {
                            for branch in &repo.branches {
                                let current = Some(branch) == repo.current.as_ref();
                                let clicked = ui
                                    .horizontal(|ui| {
                                        if let Some(texture) = previews.get(branch) {
                                            if ui
                                                .add(
                                                    egui::Button::image(
                                                        egui::Image::from_texture(texture)
                                                            .max_size(egui::vec2(36.0, 24.0)),
                                                    )
                                                    .frame(false),
                                                )
                                                .clicked()
                                                && !current
                                            {
                                                return true;
                                            }
                                        }
                                        ui.selectable_label(
                                            current,
                                            RichText::new(branch).color(branch_color(branch)),
                                        )
                                        .clicked()
                                    })
                                    .inner;
                                if clicked && !current {
                                    command = Some(Toolbar::Git(Action::Switch(branch.clone())));
                                    ui.close();
                                }
                            }
                        });
                    if let Some(texture) = previews.get(current) {
                        ui.add(egui::Image::from_texture(texture).max_size(egui::vec2(28.0, 22.0)));
                    }
                    ui.label("Variations");
                }
            });
        });
    });
    command
}

fn branch_color(branch: &str) -> egui::Color32 {
    let hash = branch.bytes().fold(0x811c9dc5_u32, |hash, byte| {
        (hash ^ u32::from(byte)).wrapping_mul(0x01000193)
    });
    let hue = (hash % 360) as f32 / 360.0;
    let lightness = 0.72_f32;
    let amplitude = 0.65 * lightness.min(1.0 - lightness);
    let channel = |offset: f32| {
        let k = (offset + hue * 12.0_f32) % 12.0_f32;
        ((lightness - amplitude * (k - 3.0_f32).min(9.0_f32 - k).clamp(-1.0, 1.0)) * 255.0) as u8
    };
    egui::Color32::from_rgb(channel(0.0), channel(8.0), channel(4.0))
}

fn suggest_name(current: Option<&str>, branches: &[String]) -> String {
    let base = current.unwrap_or("variation");
    let mut number = 2_u64;
    loop {
        let candidate = format!("{base}-v{number}");
        if !branches.contains(&candidate) {
            return candidate;
        }
        number = number.wrapping_add(1);
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn suggests_next_available_variation() {
        assert_eq!(suggest_name(Some("main"), &["main-v2".into()]), "main-v3");
        assert_eq!(
            suggest_name(Some("main-v3"), &["main-v3-v2".into()]),
            "main-v3-v3"
        );
        assert_eq!(suggest_name(None, &[]), "variation-v2");
    }
}
