mod app;
mod export;
mod history_state;
mod jobs;
mod lfs_state;
#[cfg(any(feature = "video", feature = "3d"))]
mod media;
mod panels;
mod settings;
mod theme;

fn main() -> eframe::Result {
    let path = std::env::args_os().nth(1).map(std::path::PathBuf::from);
    let options = eframe::NativeOptions {
        viewport: egui::ViewportBuilder::default()
            .with_app_id("io.github.srt8hellcat2-ui.commitcraft")
            .with_inner_size([1200.0, 800.0])
            .with_min_inner_size([820.0, 550.0]),
        ..Default::default()
    };
    eframe::run_native(
        "CommitCraft",
        options,
        Box::new(move |creation| Ok(Box::new(app::CommitCraft::new(&creation.egui_ctx, path)?))),
    )
}
