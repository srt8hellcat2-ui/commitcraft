use std::io;

pub use commitcraft_core::settings::Settings;
use commitcraft_core::settings::{ImageMode, HISTORY_DEPTHS, THUMBNAILS};
use commitcraft_creative::image_diff::DiffMode;
use egui::{ComboBox, Context, Key};

pub fn diff_mode(mode: ImageMode) -> DiffMode {
    match mode {
        ImageMode::SideBySide => DiffMode::SideBySide,
        ImageMode::Slider => DiffMode::Slider,
        ImageMode::Onion => DiffMode::Onion,
        ImageMode::Difference => DiffMode::Difference,
    }
}

const MODES: [(ImageMode, &str); 4] = [
    (ImageMode::SideBySide, "Side-by-side"),
    (ImageMode::Slider, "A/B Slider"),
    (ImageMode::Onion, "Onion"),
    (ImageMode::Difference, "Difference"),
];

pub const MODE_KEYS: [(Key, ImageMode); 4] = [
    (Key::Num1, ImageMode::SideBySide),
    (Key::Num2, ImageMode::Slider),
    (Key::Num3, ImageMode::Onion),
    (Key::Num4, ImageMode::Difference),
];

pub fn load_default() -> Settings {
    commitcraft_creative::thumbnail::data_dir()
        .map(|dir| Settings::load(&dir.join("settings.json")))
        .unwrap_or_default()
}

pub fn save_default(settings: &Settings) -> io::Result<()> {
    let dir = commitcraft_creative::thumbnail::data_dir()
        .ok_or_else(|| io::Error::other("No application data directory"))?;
    settings.save(&dir.join("settings.json"))
}

pub fn show(
    settings: &mut Settings,
    ctx: &Context,
    open: &mut bool,
    has_repo: bool,
    enabled: bool,
) -> bool {
    let mut terminal = false;
    egui::Window::new("Settings")
        .open(open)
        .collapsible(false)
        .resizable(false)
        .show(ctx, |ui| {
            ui.add_enabled_ui(enabled, |ui| {
                ComboBox::from_label("Default diff mode")
                    .selected_text(
                        MODES
                            .iter()
                            .find(|(mode, _)| *mode == settings.diff_mode)
                            .map(|(_, label)| *label)
                            .unwrap_or_default(),
                    )
                    .show_ui(ui, |ui| {
                        for (mode, label) in MODES {
                            ui.selectable_value(&mut settings.diff_mode, mode, label);
                        }
                    });
                ComboBox::from_label("Thumbnail size")
                    .selected_text(format!("{} px", settings.thumbnail_size))
                    .show_ui(ui, |ui| {
                        for size in THUMBNAILS {
                            ui.selectable_value(
                                &mut settings.thumbnail_size,
                                size,
                                format!("{size} px"),
                            );
                        }
                    });
                ComboBox::from_label("History depth")
                    .selected_text(format!("{} commits", settings.history_depth))
                    .show_ui(ui, |ui| {
                        for depth in HISTORY_DEPTHS {
                            ui.selectable_value(
                                &mut settings.history_depth,
                                depth,
                                format!("{depth} commits"),
                            );
                        }
                    });
                terminal = ui
                    .add_enabled(has_repo, egui::Button::new("Open terminal in repo"))
                    .clicked();
            });
            ui.separator();
            ui.heading("Shortcuts");
            egui::Grid::new("settings-shortcuts").show(ui, |ui| {
                for (key, action) in [
                    ("S", "Stage the selected file"),
                    ("C", "Focus the commit message"),
                    ("P", "Push"),
                    ("1", "Side-by-side"),
                    ("2", "A/B Slider"),
                    ("3", "Onion Skin"),
                    ("4", "Difference"),
                    ("Esc", "Clear selection and search"),
                    (
                        if cfg!(target_os = "macos") {
                            "Cmd+F"
                        } else {
                            "Ctrl+F"
                        },
                        "Find commits",
                    ),
                ] {
                    ui.monospace(key);
                    ui.label(action);
                    ui.end_row();
                }
            });
        });
    terminal
}
