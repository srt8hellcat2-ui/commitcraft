use std::{
    fs,
    io::Cursor,
    path::{Path, PathBuf},
};

use directories::BaseDirs;
use image::{DynamicImage, ImageFormat, ImageReader, Limits};
use sha2::{Digest, Sha256};

pub type Image = DynamicImage;

pub fn generate_thumbnail(path: &Path, max_dim: u32) -> Option<Image> {
    generate_from_bytes(path, &fs::read(path).ok()?, max_dim)
}

pub fn generate_from_bytes(path: &Path, bytes: &[u8], max_dim: u32) -> Option<Image> {
    let format = ImageFormat::from_path(path).ok()?;
    if !matches!(
        format,
        ImageFormat::Png
            | ImageFormat::Jpeg
            | ImageFormat::WebP
            | ImageFormat::Gif
            | ImageFormat::Tiff
            | ImageFormat::OpenExr
            | ImageFormat::Qoi
    ) || max_dim == 0
    {
        return None;
    }
    let cache = cache_path(&format!("{format:?}"), max_dim, bytes);
    if let Some(cached) = cache.as_deref().and_then(|path| image::open(path).ok()) {
        return Some(cached);
    }

    let mut reader = ImageReader::with_format(Cursor::new(bytes), format);
    let mut limits = Limits::default();
    limits.max_image_width = Some(16_384);
    limits.max_image_height = Some(16_384);
    reader.limits(limits);
    let image = reader.decode().ok()?;
    let image = if image.width().max(image.height()) > max_dim {
        image.thumbnail(max_dim, max_dim)
    } else {
        image
    };
    let image = DynamicImage::ImageRgba8(image.into_rgba8());
    save_cached(cache.as_deref(), &image);
    Some(image)
}

pub fn data_dir() -> Option<PathBuf> {
    Some(BaseDirs::new()?.data_local_dir().join("commitcraft"))
}

pub(crate) fn cache_path(kind: &str, size: u32, bytes: &[u8]) -> Option<PathBuf> {
    let base = data_dir()?;
    let mut key = Sha256::new();
    key.update(format!("{kind}:{size}:"));
    key.update(bytes);
    Some(base.join("cache").join(format!("{:x}.png", key.finalize())))
}

pub(crate) fn save_cached(path: Option<&Path>, image: &Image) {
    let Some(path) = path else { return };
    let Some(parent) = path.parent() else { return };
    if fs::create_dir_all(parent).is_ok() {
        if let Ok(mut temp) = tempfile::NamedTempFile::new_in(parent) {
            if image.write_to(&mut temp, ImageFormat::Png).is_ok() {
                let _ = temp.persist(path);
            }
        }
    }
}

pub fn color_image(image: Image) -> egui::ColorImage {
    let rgba = image.into_rgba8();
    egui::ColorImage::from_rgba_unmultiplied(
        [rgba.width() as usize, rgba.height() as usize],
        rgba.as_raw(),
    )
}

pub struct FilmFrame {
    pub sha: String,
    pub date: String,
    pub thumbnail: Option<egui::TextureHandle>,
}

pub fn filmstrip(
    ui: &mut egui::Ui,
    frames: &[FilmFrame],
    selected: Option<&str>,
) -> Option<String> {
    let mut next = None;
    egui::ScrollArea::horizontal()
        .id_salt("image-versions")
        .show(ui, |ui| {
            ui.horizontal(|ui| {
                for frame in frames {
                    ui.allocate_ui_with_layout(
                        egui::vec2(84.0, 72.0),
                        egui::Layout::top_down(egui::Align::Center),
                        |ui| {
                            let active = selected == Some(&frame.sha);
                            let button = match &frame.thumbnail {
                                Some(texture) => egui::Button::image(
                                    egui::Image::from_texture(texture)
                                        .max_size(egui::vec2(64.0, 40.0)),
                                ),
                                None => egui::Button::new("No preview"),
                            };
                            if ui
                                .add(button.min_size(egui::vec2(70.0, 48.0)).selected(active))
                                .on_hover_text(&frame.sha)
                                .clicked()
                                && !active
                            {
                                next = Some(frame.sha.clone());
                            }
                            ui.label(egui::RichText::new(&frame.date).small());
                        },
                    );
                }
            });
        });
    next
}

#[cfg(test)]
mod tests {
    use super::*;
    use image::Rgba;

    #[test]
    fn scales_png_and_preserves_aspect_ratio() {
        let dir = tempfile::tempdir().unwrap();
        let path = dir.path().join("swatch.png");
        image::RgbaImage::from_pixel(64, 32, Rgba([30, 90, 200, 255]))
            .save(&path)
            .unwrap();
        let thumbnail = generate_thumbnail(&path, 16).unwrap();
        assert_eq!((thumbnail.width(), thumbnail.height()), (16, 8));
        assert_eq!(thumbnail.into_rgba8().get_pixel(0, 0).0, [30, 90, 200, 255]);
    }

    #[test]
    fn ignores_non_images_and_invalid_images() {
        let dir = tempfile::tempdir().unwrap();
        for name in ["note.txt", "broken.png"] {
            let path = dir.path().join(name);
            fs::write(&path, b"plain text").unwrap();
            assert!(generate_thumbnail(&path, 32).is_none());
        }
    }

    #[test]
    fn gif_uses_first_frame() {
        let mut data = Vec::new();
        let red = [250, 0, 0, 255];
        {
            let mut encoder = image::codecs::gif::GifEncoder::new(&mut data);
            for pixel in [red, [0, 0, 250, 255]] {
                let buffer = image::RgbaImage::from_pixel(4, 4, Rgba(pixel));
                encoder.encode_frame(image::Frame::new(buffer)).unwrap();
            }
        }
        let thumb = generate_from_bytes(Path::new("clip.gif"), &data, 16)
            .unwrap()
            .into_rgba8();
        assert_eq!(thumb.get_pixel(0, 0).0, red);
    }
}
