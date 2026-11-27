use egui::{vec2, Color32, Pos2, Rect, Sense, TextureHandle, Ui, Vec2};

pub struct ImageDiff {
    zoom: f32,
    pan: Vec2,
    panning: bool,
}

impl Default for ImageDiff {
    fn default() -> Self {
        Self {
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
    pub fn side_by_side(&mut self, ui: &mut Ui, old: Frame<'_>, new: Frame<'_>) {
        ui.horizontal(|ui| {
            ui.label("Scroll to zoom · Middle-drag to pan");
            if ui
                .button(format!("{:.0}% · Reset", self.zoom * 100.0))
                .clicked()
            {
                *self = Self::default();
            }
        });
        let width = ((ui.available_width() - 12.0) / 2.0).max(90.0);
        let height = (ui.available_height() - 32.0).max(95.0);
        egui::ScrollArea::horizontal().show(ui, |ui| {
            ui.horizontal(|ui| {
                let before = canvas(ui, "Before", vec2(width, height));
                let after = canvas(ui, "After", vec2(width, height));
                let (hovered, scroll, movement, pressed, down) = ui.input(|input| {
                    let hovered = input.pointer.hover_pos().is_some_and(|pointer| {
                        ui.clip_rect().contains(pointer)
                            && (before.contains(pointer) || after.contains(pointer))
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

                let largest = [old, new]
                    .into_iter()
                    .fold(Vec2::splat(1.0), |size, frame| match frame {
                        Frame::Image(texture) => size.max(texture.size_vec2()),
                        _ => size,
                    });
                let fit = (width / largest.x).min(height / largest.y);
                self.paint(ui, before, old, fit);
                self.paint(ui, after, new, fit);
            });
        });
    }

    fn paint(&self, ui: &mut Ui, rect: Rect, frame: Frame<'_>, fit: f32) {
        let mut canvas = ui.new_child(egui::UiBuilder::new().max_rect(rect));
        canvas.set_clip_rect(rect.intersect(ui.clip_rect()));
        canvas
            .painter()
            .rect_filled(rect, 4.0, Color32::from_rgb(18, 20, 25));
        let cell = 12.0;
        let cols = (rect.width() / cell).ceil() as usize;
        let rows = (rect.height() / cell).ceil() as usize;
        for row in 0..rows {
            for col in (row % 2..cols).step_by(2) {
                let origin = rect.min + vec2(col as f32, row as f32) * cell;
                canvas.painter().rect_filled(
                    Rect::from_min_size(origin, Vec2::splat(cell)).intersect(rect),
                    0.0,
                    Color32::from_rgb(25, 28, 35),
                );
            }
        }
        match frame {
            Frame::Image(texture) => {
                let image_rect = Rect::from_center_size(
                    rect.center() + self.pan,
                    texture.size_vec2() * fit * self.zoom,
                );
                canvas.put(
                    image_rect,
                    egui::Image::from_texture(texture).fit_to_exact_size(image_rect.size()),
                );
            }
            Frame::Missing => caption(&canvas, rect.center(), "No file"),
            Frame::Unreadable => caption(&canvas, rect.center(), "Image could not be decoded"),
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
