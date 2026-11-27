use egui::{Button, Color32, RichText, TextEdit, Ui};

use crate::{
    jobs::{Action, Snapshot},
    theme,
};

pub const MESSAGE_ID: &str = "commit-message";

pub fn show(ui: &mut Ui, repo: &Snapshot, message: &mut String, enabled: bool) -> Option<Action> {
    let mut action = None;
    ui.horizontal_centered(|ui| {
        ui.label(RichText::new("Commit").size(16.0).strong());
        ui.label(RichText::new(format!("{} staged", repo.status.staged.len())).color(theme::MUTED));
        ui.add_space(6.0);
        ui.add_enabled(
            enabled,
            TextEdit::multiline(message)
                .id(egui::Id::new(MESSAGE_ID))
                .desired_rows(2)
                .desired_width((ui.available_width() - 260.0).max(90.0))
                .hint_text("Write a commit message"),
        );
        let ready = enabled && !repo.status.staged.is_empty() && !message.trim().is_empty();
        let text = RichText::new("Commit").strong();
        let button = if ready {
            Button::new(text.color(Color32::from_rgb(26, 19, 58))).fill(theme::ACCENT)
        } else {
            Button::new(text)
        };
        if ui
            .add_enabled(ready, button.min_size(egui::vec2(80.0, 29.0)))
            .clicked()
        {
            action = Some(Action::Commit(message.trim().to_owned()));
        }
        ui.separator();
        if ui.add_enabled(enabled, Button::new("Push")).clicked() {
            action = Some(Action::Push);
        }
        if ui.add_enabled(enabled, Button::new("Pull")).clicked() {
            action = Some(Action::Pull);
        }
    });
    action
}
