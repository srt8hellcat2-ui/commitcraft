use commitcraft_core::lfs::{FetchError, Progress};
use tokio::sync::watch;

#[derive(Default)]
pub struct LfsState {
    pub progress: Option<Progress>,
    pub cancel: Option<watch::Sender<bool>>,
    pub result: Option<String>,
}

impl LfsState {
    pub fn finish(&mut self, result: anyhow::Result<Result<(), FetchError>>) {
        self.cancel = None;
        self.result = Some(match result {
            Ok(Ok(())) => "LFS object downloaded".into(),
            Ok(Err(error)) => error.to_string(),
            Err(error) => error.to_string(),
        });
    }

    pub fn show(&self, ui: &mut egui::Ui) {
        if let Some(cancel) = &self.cancel {
            ui.horizontal(|ui| {
                let (fraction, label) =
                    self.progress
                        .map_or((0.0, "Starting download…".to_owned()), |p| {
                            let object = if p.object_size == 0 {
                                0.0
                            } else {
                                (p.bytes as f32 / p.object_size as f32).clamp(0.0, 1.0)
                            };
                            let fraction = (p.completed as f32 + object) / p.total.max(1) as f32;
                            (fraction, format!("{} / {} bytes", p.bytes, p.object_size))
                        });
                ui.add(
                    egui::ProgressBar::new(fraction)
                        .desired_width(225.0)
                        .animate(true)
                        .text(label),
                );
                if ui
                    .add_enabled(!*cancel.borrow(), egui::Button::new("Cancel"))
                    .clicked()
                {
                    let _ = cancel.send(true);
                }
            });
        } else if let Some(result) = &self.result {
            ui.label(result);
        }
    }
}
