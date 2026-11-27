use egui::{vec2, Color32, Pos2, Rect, Sense, TextureHandle, Ui, Vec2};

#[derive(Clone, Copy, Debug, Default, Eq, PartialEq)]
pub enum DiffMode {
    #[default]
    SideBySide,
    Slider,
    Onion,
    Difference,
    #[cfg(feature = "video")]
    Video,
}

impl DiffMode {
    pub const ALL: [(Self, &'static str); 4] = [
        (Self::SideBySide, "Side-by-side"),
        (Self::Slider, "A/B Slider"),
        (Self::Onion, "Onion"),
        (Self::Difference, "Difference"),
    ];
}

pub struct ImageDiff {
    pub mode: DiffMode,
    split: f32,
    opacity: f32,
    zoom: f32,
    pan: Vec2,
    panning: bool,
}

impl Default for ImageDiff {
    fn default() -> Self {
        Self {
            mode: DiffMode::default(),
            split: 0.5,
            opacity: 0.5,
            zoom: 1.0,
            pan: Vec2::ZERO,
            panning: false,
        }
    }
}

#[derive(Clone, Copy)]
pub enum Frame<'a> {
    Image(&'a TextureHandle),
    Missing,
    Unreadable,
}

impl ImageDiff {
    pub fn show(
        &mut self,
        ui: &mut Ui,
        old: Frame<'_>,
        new: Frame<'_>,
        delta: Option<&TextureHandle>,
    ) {
        ui.horizontal_wrapped(|ui| {
            ui.label("Scroll to zoom · Middle-drag to pan");
            if ui
                .button(format!("{:.0}% · Reset", self.zoom * 100.0))
                .clicked()
            {
                self.zoom = 1.0;
                self.pan = Vec2::ZERO;
            }
            if self.mode == DiffMode::Onion {
                ui.add(egui::Slider::new(&mut self.opacity, 0.0..=1.0).text("Before opacity"));
            }
        });
        if self.mode == DiffMode::SideBySide {
            self.side_by_side(ui, old, new);
            return;
        }
        let size = vec2(
            ui.available_width().max(1.0),
            ui.available_height().max(76.0),
        );
        let (rect, response) = ui.allocate_exact_size(size, Sense::click_and_drag());
        self.navigate(ui, &[rect]);
        self.background(ui, rect);
        let fit = fit(rect.size(), old, new);
        match self.mode {
            DiffMode::Slider => {
                if let Some(pointer) = response.interact_pointer_pos().filter(|_| {
                    response.clicked_by(egui::PointerButton::Primary)
                        || response.dragged_by(egui::PointerButton::Primary)
                }) {
                    self.split = ((pointer.x - rect.left()) / rect.width()).clamp(0.0, 1.0);
                }
                let x = rect.left() + rect.width() * self.split;
                let left = Rect::from_min_max(rect.min, egui::pos2(x, rect.bottom()));
                let right = Rect::from_min_max(egui::pos2(x, rect.top()), rect.max);
                self.layer(ui, rect, left, old, fit, 1.0);
                self.layer(ui, rect, right, new, fit, 1.0);
                let painter = ui.painter_at(rect);
                painter.vline(
                    x,
                    rect.y_range(),
                    egui::Stroke::new(2.0_f32, Color32::WHITE),
                );
                let center = egui::pos2(x, rect.center().y);
                painter.rect_filled(
                    Rect::from_center_size(center, vec2(16.0, 28.0)),
                    5.0,
                    Color32::WHITE,
                );
                response.on_hover_cursor(egui::CursorIcon::ResizeHorizontal);
            }
            DiffMode::Onion => {
                if matches!(new, Frame::Image(_)) {
                    self.layer(ui, rect, rect, new, fit, 1.0);
                }
                if matches!(old, Frame::Image(_)) || !matches!(new, Frame::Image(_)) {
                    self.layer(ui, rect, rect, old, fit, self.opacity);
                }
            }
            DiffMode::Difference => match delta {
                Some(texture) => self.layer(ui, rect, rect, Frame::Image(texture), fit, 1.0),
                None => caption(ui, rect.center(), "Difference unavailable"),
            },
            DiffMode::SideBySide => {}
            #[cfg(feature = "video")]
            DiffMode::Video => {}
        }
    }

    pub fn side_by_side(&mut self, ui: &mut Ui, old: Frame<'_>, new: Frame<'_>) {
        let width = ((ui.available_width() - 12.0) / 2.0).max(90.0);
        let height = (ui.available_height() - 32.0).max(95.0);
        egui::ScrollArea::horizontal().show(ui, |ui| {
            ui.horizontal(|ui| {
                let before = canvas(ui, "Before", vec2(width, height));
                let after = canvas(ui, "After", vec2(width, height));
                self.navigate(ui, &[before, after]);
                let fit = fit(vec2(width, height), old, new);
                for (rect, frame) in [(before, old), (after, new)] {
                    self.background(ui, rect);
                    self.layer(ui, rect, rect, frame, fit, 1.0);
                }
            });
        });
    }

    fn navigate(&mut self, ui: &Ui, areas: &[Rect]) {
        let (hovered, scroll, movement, pressed, down) = ui.input(|input| {
            let hovered = input.pointer.hover_pos().is_some_and(|pointer| {
                ui.clip_rect().contains(pointer) && areas.iter().any(|area| area.contains(pointer))
            });
            let middle = egui::PointerButton::Middle;
            (
                hovered,
                input.smooth_scroll_delta.y,
                input.pointer.delta(),
                input.pointer.button_pressed(middle),
                input.pointer.button_down(middle),
            )
        });
        if hovered {
            self.zoom = (self.zoom * (scroll * 0.004).exp()).clamp(0.15, 16.0);
        }
        if !down {
            self.panning = false;
        } else if self.panning {
            self.pan += movement;
        } else if hovered && pressed {
            self.panning = true;
        }
    }

    fn background(&self, ui: &Ui, rect: Rect) {
        let painter = ui.painter_at(rect);
        painter.rect_filled(rect, 4.0, Color32::from_rgb(18, 20, 25));
        let cell = 12.0;
        let cols = (rect.width() / cell).ceil() as usize;
        let rows = (rect.height() / cell).ceil() as usize;
        for row in 0..rows {
            for col in (row % 2..cols).step_by(2) {
                let origin = rect.min + vec2(col as f32, row as f32) * cell;
                painter.rect_filled(
                    Rect::from_min_size(origin, Vec2::splat(cell)).intersect(rect),
                    0.0,
                    Color32::from_rgb(25, 28, 35),
                );
            }
        }
    }

    fn layer(&self, ui: &mut Ui, rect: Rect, clip: Rect, frame: Frame<'_>, fit: f32, opacity: f32) {
        let mut canvas = ui.new_child(egui::UiBuilder::new().max_rect(clip));
        canvas.set_clip_rect(clip.intersect(ui.clip_rect()));
        match frame {
            Frame::Image(texture) => {
                let image_rect = Rect::from_center_size(
                    rect.center() + self.pan,
                    texture.size_vec2() * fit * self.zoom,
                );
                canvas.put(
                    image_rect,
                    egui::Image::from_texture(texture)
                        .fit_to_exact_size(image_rect.size())
                        .tint(Color32::WHITE.gamma_multiply(opacity)),
                );
            }
            Frame::Missing => caption(&canvas, clip.center(), "No file"),
            Frame::Unreadable => caption(&canvas, clip.center(), "Image could not be decoded"),
        }
    }
}

fn canvas(ui: &mut Ui, label: &str, size: Vec2) -> Rect {
    ui.vertical(|ui| {
        ui.strong(label);
        ui.allocate_exact_size(size, Sense::hover()).0
    })
    .inner
}

fn caption(ui: &Ui, position: Pos2, label: &str) {
    ui.painter().text(
        position,
        egui::Align2::CENTER_CENTER,
        label,
        egui::FontId::proportional(13.0),
        ui.visuals().weak_text_color(),
    );
}

fn fit(size: Vec2, old: Frame<'_>, new: Frame<'_>) -> f32 {
    let largest = [old, new]
        .into_iter()
        .fold(Vec2::splat(1.0), |size, frame| match frame {
            Frame::Image(texture) => size.max(texture.size_vec2()),
            _ => size,
        });
    (size.x / largest.x).min(size.y / largest.y)
}

pub fn pixel_difference(
    old: Option<&egui::ColorImage>,
    new: Option<&egui::ColorImage>,
) -> Option<egui::ColorImage> {
    if old.is_none() && new.is_none() {
        return None;
    }
    let sizes = [old, new].map(|image| image.map_or([0, 0], |image| image.size));
    let width = sizes[0][0].max(sizes[1][0]);
    let height = sizes[0][1].max(sizes[1][1]);
    let sample = |image: Option<&egui::ColorImage>, x: usize, y: usize| {
        let Some(image) = image else {
            return Color32::TRANSPARENT;
        };
        let x0 = (width - image.size[0]) / 2;
        let y0 = (height - image.size[1]) / 2;
        if (x0..x0 + image.size[0]).contains(&x) && (y0..y0 + image.size[1]).contains(&y) {
            image.pixels[(y - y0) * image.size[0] + x - x0]
        } else {
            Color32::TRANSPARENT
        }
    };
    let mut pixels = Vec::with_capacity(width * height);
    for y in 0..height {
        for x in 0..width {
            let before = sample(old, x, y);
            let after = sample(new, x, y);
            let delta = before
                .to_array()
                .into_iter()
                .zip(after.to_array())
                .map(|(a, b)| a.abs_diff(b))
                .max()
                .unwrap_or_default();
            if delta == 0 {
                pixels.push(Color32::from_rgb(
                    12 + after.r() / 5,
                    12 + after.g() / 5,
                    12 + after.b() / 5,
                ));
            } else {
                pixels.push(Color32::from_rgb(
                    115 + (u16::from(delta) * 140 / 255) as u8,
                    20,
                    30,
                ));
            }
        }
    }
    Some(egui::ColorImage::new([width, height], pixels))
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn difference_marks_color_and_alpha_changes() {
        let old = egui::ColorImage::new(
            [3, 1],
            vec![Color32::WHITE, Color32::BLUE, Color32::TRANSPARENT],
        );
        let new = egui::ColorImage::new([3, 1], vec![Color32::WHITE, Color32::RED, Color32::BLACK]);
        let diff = pixel_difference(Some(&old), Some(&new)).unwrap();
        assert_eq!(
            diff.pixels,
            [
                Color32::from_gray(63),
                Color32::from_rgb(255, 20, 30),
                Color32::from_rgb(255, 20, 30)
            ]
        );
    }
}
