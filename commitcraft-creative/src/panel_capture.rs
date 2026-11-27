use std::{io, path::Path};

use egui::{ColorImage, Rect};
use image::{imageops::FilterType, RgbaImage};

pub fn save_png(
    screenshot: &ColorImage,
    rect: Rect,
    scale: f32,
    path: &Path,
) -> image::ImageResult<()> {
    render(screenshot, rect, scale)?.save_with_format(path, image::ImageFormat::Png)
}

fn render(screenshot: &ColorImage, rect: Rect, scale: f32) -> io::Result<RgbaImage> {
    let [frame_width, frame_height] = screenshot.size;
    let pixel =
        |value: f32, limit: usize| (value * scale).round().clamp(0.0, limit as f32) as usize;
    let (left, top) = (
        pixel(rect.left(), frame_width),
        pixel(rect.top(), frame_height),
    );
    let (right, bottom) = (
        pixel(rect.right(), frame_width),
        pixel(rect.bottom(), frame_height),
    );
    if right <= left || bottom <= top {
        return Err(io::Error::other(
            "The diff panel is outside the captured window",
        ));
    }
    let (width, height) = ((right - left) as u32, (bottom - top) as u32);
    let mut rgba = Vec::with_capacity((width * height * 4) as usize);
    for y in top..bottom {
        for pixel in &screenshot.pixels[y * frame_width + left..y * frame_width + right] {
            rgba.extend(pixel.to_srgba_unmultiplied());
        }
    }
    let crop = RgbaImage::from_raw(width, height, rgba)
        .ok_or_else(|| io::Error::other("Invalid captured diff pixels"))?;
    Ok(image::imageops::resize(
        &crop,
        width * 2,
        height * 2,
        FilterType::Lanczos3,
    ))
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn export_crops_and_doubles_the_panel() {
        let rect = Rect::from_min_max(egui::pos2(1.0, 1.0), egui::pos2(3.0, 3.0));
        let mut frame = ColorImage::filled([4, 4], egui::Color32::BLACK);
        for y in 1..3 {
            for x in 1..3 {
                frame[(x, y)] = egui::Color32::RED;
            }
        }
        let image = render(&frame, rect, 1.0).unwrap();
        assert_eq!(image.dimensions(), (4, 4));
        assert!(image.pixels().all(|pixel| pixel.0 == [255, 0, 0, 255]));
    }
}
