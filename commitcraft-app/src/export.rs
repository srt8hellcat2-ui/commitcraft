use std::{path::PathBuf, sync::Arc};

use anyhow::{Context as _, Result};
use egui::{ColorImage, Context, Event, Rect, UserData, ViewportCommand};

#[derive(Clone)]
pub struct Export {
    root: PathBuf,
    filename: String,
    rect: Rect,
    scale: f32,
}

impl Export {
    pub fn request(ctx: &Context, root: PathBuf, filename: String, rect: Rect) {
        ctx.send_viewport_cmd(ViewportCommand::Screenshot(UserData::new(Self {
            root,
            filename,
            rect,
            scale: ctx.pixels_per_point(),
        })));
    }

    pub fn capture(ctx: &Context) -> Option<(Self, Arc<ColorImage>)> {
        ctx.input(|input| {
            input.events.iter().find_map(|event| {
                if let Event::Screenshot {
                    user_data, image, ..
                } = event
                {
                    let request = user_data.data.as_ref()?.downcast_ref::<Self>()?;
                    return Some((request.clone(), image.clone()));
                }
                None
            })
        })
    }

    pub fn save(&self, screenshot: &ColorImage) -> Result<Option<PathBuf>> {
        let Some(path) = rfd::FileDialog::new()
            .add_filter("PNG image", &["png"])
            .set_directory(&self.root)
            .set_file_name(&self.filename)
            .save_file()
        else {
            return Ok(None);
        };
        let path = if !path
            .extension()
            .is_some_and(|ext| ext.eq_ignore_ascii_case("png"))
        {
            path.with_extension("png")
        } else {
            path
        };
        commitcraft_creative::panel_capture::save_png(screenshot, self.rect, self.scale, &path)
            .with_context(|| format!("Save {}", path.display()))?;
        Ok(Some(path))
    }
}
