use std::path::Path;

use egui::{ColorImage, TextureHandle};
use ffmpeg_next as ffmpeg;

const COUNT: usize = 8;

pub fn is_video_path(path: &Path) -> bool {
    path.extension()
        .and_then(|ext| ext.to_str())
        .is_some_and(|ext| {
            matches!(
                ext.to_ascii_lowercase().as_str(),
                "mp4" | "mov" | "webm" | "mkv"
            )
        })
}

#[derive(Debug)]
pub enum VideoError {
    Decode(ffmpeg::Error),
    MissingDuration,
    MissingFrame,
}

impl std::fmt::Display for VideoError {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        match self {
            Self::Decode(error) => write!(f, "FFmpeg: {error}"),
            Self::MissingDuration => f.write_str("The video does not report a duration"),
            Self::MissingFrame => {
                f.write_str("The video has no decodable frame at the requested position")
            }
        }
    }
}

impl std::error::Error for VideoError {}

impl From<ffmpeg::Error> for VideoError {
    fn from(error: ffmpeg::Error) -> Self {
        Self::Decode(error)
    }
}

pub struct VideoSamples([Vec<Sample>; 2]);

struct Sample {
    seconds: f64,
    image: ColorImage,
    thumbnail: ColorImage,
}

impl VideoSamples {
    pub fn extract(old: &Path, new: &Path) -> Result<Self, VideoError> {
        ffmpeg::init()?;
        Ok(Self([extract(old)?, extract(new)?]))
    }

    pub fn frame_count(&self) -> usize {
        self.0[0].len()
    }
}

fn open_video(path: &Path) -> Result<ffmpeg::format::context::Input, VideoError> {
    if path.to_str().is_none() {
        return Err(ffmpeg::Error::InvalidData.into());
    }
    let mut options = ffmpeg::Dictionary::new();
    options.set("protocol_whitelist", "file");
    options.set("format_whitelist", "mov,matroska,webm");
    options.set("enable_drefs", "0");
    Ok(ffmpeg::format::input_with_dictionary(path, options)?)
}

fn extract(path: &Path) -> Result<Vec<Sample>, VideoError> {
    let mut input = open_video(path)?;
    let stream = input
        .streams()
        .best(ffmpeg::media::Type::Video)
        .ok_or(ffmpeg::Error::StreamNotFound)?;
    let index = stream.index();
    let time_base = f64::from(stream.time_base());
    let start = stream.start_time();
    let start = if start == ffmpeg::ffi::AV_NOPTS_VALUE {
        0.0
    } else {
        start as f64 * time_base
    };
    let duration = if stream.duration() > 0 {
        stream.duration() as f64 * time_base
    } else {
        input.duration() as f64 / f64::from(ffmpeg::ffi::AV_TIME_BASE)
    };
    let mut decoder = ffmpeg::codec::context::Context::from_parameters(stream.parameters())?
        .decoder()
        .video()?;
    let duration = if duration.is_finite() && duration > 0.0 {
        duration
    } else {
        // Live WebM recordings may omit the duration and seek table.
        let end = input
            .packets()
            .filter_map(|(stream, packet)| {
                if stream.index() != index {
                    return None;
                }
                let pts = packet.pts().or_else(|| packet.dts())?;
                Some((pts.saturating_add(packet.duration().max(1))) as f64 * time_base)
            })
            .reduce(f64::max)
            .ok_or(VideoError::MissingDuration)?;
        input = open_video(path)?;
        if end <= start {
            return Err(VideoError::MissingDuration);
        }
        end - start
    };
    let mut samples = Vec::with_capacity(COUNT);
    for step in 0..COUNT {
        let seconds = duration * step as f64 / COUNT as f64;
        let target = start + seconds;
        if step > 0 {
            let timestamp = (target * f64::from(ffmpeg::ffi::AV_TIME_BASE)).round() as i64;
            if input.seek(timestamp, ..timestamp).is_err() {
                input = open_video(path)?;
            }
            decoder.flush();
        }
        let frame = frame_at(&mut input, &mut decoder, index, time_base, target)?;
        samples.push(sample(frame, seconds)?);
    }
    Ok(samples)
}

fn frame_at(
    input: &mut ffmpeg::format::context::Input,
    decoder: &mut ffmpeg::decoder::Video,
    index: usize,
    time_base: f64,
    target: f64,
) -> Result<ffmpeg::frame::Video, VideoError> {
    let mut latest = None;
    let mut receive = |decoder: &mut ffmpeg::decoder::Video| {
        let mut frame = ffmpeg::frame::Video::empty();
        loop {
            match decoder.receive_frame(&mut frame) {
                Ok(()) => {
                    let reached = frame
                        .timestamp()
                        .is_none_or(|pts| pts as f64 * time_base + 0.000001 >= target);
                    if reached {
                        return Ok(Some(frame));
                    }
                    latest = Some(std::mem::replace(&mut frame, ffmpeg::frame::Video::empty()));
                }
                Err(ffmpeg::Error::Other { errno }) if errno == ffmpeg::error::EAGAIN => {
                    return Ok(None)
                }
                Err(ffmpeg::Error::Eof) => return Ok(None),
                Err(error) => return Err(error),
            }
        }
    };
    for (stream, packet) in input.packets() {
        if stream.index() == index {
            decoder.send_packet(&packet)?;
            if let Some(frame) = receive(decoder)? {
                return Ok(frame);
            }
        }
    }
    decoder.send_eof()?;
    receive(decoder)?.or(latest).ok_or(VideoError::MissingFrame)
}

fn sample(frame: ffmpeg::frame::Video, seconds: f64) -> Result<Sample, VideoError> {
    let [width, height] = [frame.width(), frame.height()];
    let mut converter = ffmpeg::software::scaling::Context::get(
        frame.format(),
        width,
        height,
        ffmpeg::format::Pixel::RGBA,
        width,
        height,
        ffmpeg::software::scaling::Flags::BILINEAR,
    )?;
    let mut rgba = ffmpeg::frame::Video::empty();
    converter.run(&frame, &mut rgba)?;
    let row_bytes = width as usize * 4;
    let bytes: Vec<u8> = rgba
        .data(0)
        .chunks(rgba.stride(0))
        .take(height as usize)
        .flat_map(|row| row[..row_bytes].iter().copied())
        .collect();
    let decoded =
        image::RgbaImage::from_raw(width, height, bytes).ok_or(VideoError::MissingFrame)?;
    let decoded = image::DynamicImage::ImageRgba8(decoded);
    let thumb = decoded.thumbnail(112, 68).into_rgba8();
    let decoded = decoded.into_rgba8();
    Ok(Sample {
        seconds,
        image: ColorImage::from_rgba_unmultiplied(
            [width as usize, height as usize],
            decoded.as_raw(),
        ),
        thumbnail: ColorImage::from_rgba_unmultiplied(
            [thumb.width() as usize, thumb.height() as usize],
            thumb.as_raw(),
        ),
    })
}

pub struct VideoDiff {
    samples: VideoSamples,
    thumbnails: [Vec<TextureHandle>; 2],
    selected: usize,
    full_row: Option<usize>,
    full: Option<TextureHandle>,
}

impl VideoDiff {
    pub fn new(ctx: &egui::Context, samples: VideoSamples) -> Self {
        let thumbnails = std::array::from_fn(|row| {
            samples.0[row]
                .iter()
                .map(|sample| {
                    ctx.load_texture(
                        "video sample",
                        sample.thumbnail.clone(),
                        egui::TextureOptions::LINEAR,
                    )
                })
                .collect()
        });
        Self {
            samples,
            thumbnails,
            selected: 0,
            full_row: None,
            full: None,
        }
    }

    pub fn show(&mut self, ui: &mut egui::Ui) {
        egui::ScrollArea::vertical()
            .id_salt("video-panel")
            .show(ui, |ui| {
                ui.horizontal(|ui| {
                    ui.spacing_mut().slider_width = (ui.available_width() * 0.45).min(260.0);
                    ui.add(
                        egui::Slider::new(&mut self.selected, 0..=self.samples.frame_count() - 1)
                            .show_value(false)
                            .text("Timeline"),
                    );
                    ui.label(format!(
                        "Frame {} / {}",
                        self.selected + 1,
                        self.samples.frame_count()
                    ));
                });
                let width = ((ui.available_width() - 84.0) / self.samples.frame_count() as f32)
                    .clamp(52.0, 100.0);
                egui::ScrollArea::horizontal()
                    .id_salt("video-samples")
                    .show(ui, |ui| {
                        ui.spacing_mut().button_padding = egui::vec2(3.0, 3.0);
                        egui::Grid::new("video-frame-grid")
                            .spacing(egui::vec2(5.0, 6.0))
                            .show(ui, |ui| {
                                for (row, label) in ["Before", "After"].into_iter().enumerate() {
                                    ui.strong(label);
                                    for (index, texture) in self.thumbnails[row].iter().enumerate()
                                    {
                                        let image = egui::Image::from_texture(texture)
                                            .max_size(egui::vec2(width - 6.0, 45.0));
                                        let button = egui::Button::image(image)
                                            .min_size(egui::vec2(width, 51.0))
                                            .selected(self.selected == index);
                                        if ui
                                            .add(button)
                                            .on_hover_text(format!(
                                                "{:.2} s",
                                                self.samples.0[row][index].seconds
                                            ))
                                            .clicked()
                                        {
                                            self.selected = index;
                                            self.full_row = Some(row);
                                        }
                                    }
                                    ui.end_row();
                                }
                            });
                    });
                if let Some(row) = self.full_row {
                    self.load_full(ui.ctx());
                    ui.horizontal(|ui| {
                        let image = &self.samples.0[row][self.selected];
                        ui.label(format!(
                            "{} · {:.2} s · {} × {}",
                            ["Before", "After"][row],
                            image.seconds,
                            image.image.size[0],
                            image.image.size[1]
                        ));
                        if ui.button("Close frame").clicked() {
                            self.full_row = None;
                            self.full = None;
                        }
                    });
                    if let Some(texture) = &self.full {
                        egui::ScrollArea::horizontal()
                            .id_salt("full-frame")
                            .show(ui, |ui| {
                                ui.add(
                                    egui::Image::from_texture(texture).fit_to_original_size(1.0),
                                );
                            });
                    }
                }
            });
    }

    fn load_full(&mut self, ctx: &egui::Context) {
        if let Some(row) = self.full_row {
            let name = format!("video frame {row}:{}", self.selected);
            if self
                .full
                .as_ref()
                .is_none_or(|texture| texture.name() != name)
            {
                self.full = Some(ctx.load_texture(
                    name,
                    self.samples.0[row][self.selected].image.clone(),
                    egui::TextureOptions::LINEAR,
                ));
            }
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn samples_eight_evenly_spaced_frames_at_source_resolution() {
        let path = Path::new(env!("CARGO_MANIFEST_DIR")).join("tests/fixtures");
        let samples =
            VideoSamples::extract(&path.join("sample.mp4"), &path.join("live.webm")).unwrap();
        assert_eq!(samples.frame_count(), COUNT);
        for row in &samples.0 {
            assert_eq!(row.len(), COUNT);
            assert!(row.iter().all(|frame| frame.image.size == [64, 48]));
            let step = row[1].seconds - row[0].seconds;
            assert!(step > 0.0);
            assert!(row
                .windows(2)
                .all(|pair| ((pair[1].seconds - pair[0].seconds) - step).abs() < 1e-6));
            assert_ne!(row[0].image.pixels, row[7].image.pixels);
        }
    }
}
