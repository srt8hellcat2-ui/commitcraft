use std::collections::HashMap;

use egui::{pos2, vec2, Align2, Color32, FontId, Rect, Sense, Stroke, TextureHandle, Ui};
use time::{macros::format_description, OffsetDateTime};

use crate::{
    jobs::{Selection, Snapshot, Source},
    theme,
};

const COLORS: [Color32; 5] = [
    theme::ACCENT,
    theme::GREEN,
    Color32::from_rgb(122, 177, 252),
    Color32::from_rgb(246, 185, 132),
    Color32::from_rgb(244, 145, 203),
];

pub fn show(
    ui: &mut Ui,
    repo: &Snapshot,
    previews: &HashMap<String, TextureHandle>,
    selected: Option<&Selection>,
) -> Option<Selection> {
    theme::heading(ui, "History", Some(repo.commits.len()));
    if repo.commits.is_empty() {
        theme::empty(ui, "Commits will appear here.");
        return None;
    }
    ui.add_space(6.0);

    let width = ui.available_width();
    let cell = 11.0;
    let graph_width = ((repo
        .graph
        .rows
        .iter()
        .map(|row| {
            row.edges
                .iter()
                .map(|edge| edge.1)
                .max()
                .unwrap_or(row.column)
                .max(row.column)
        })
        .max()
        .unwrap_or(0)
        + 1) as f32
        * cell
        + 17.0)
        .min(width * 0.4);
    let mut result = None;
    egui::ScrollArea::vertical()
        .id_salt("history-scroll")
        .auto_shrink([false; 2])
        .show(ui, |ui| {
            ui.spacing_mut().item_spacing.y = 0.0;
            for row in &repo.graph.rows {
                let commit = &repo.commits[row.commit];
                let is_selected = selected.is_some_and(|selection| {
                matches!(&selection.source, Source::Commit(sha) if *sha == commit.sha)
            });
                let (rect, response) =
                    ui.allocate_exact_size(vec2(ui.available_width(), 58.0), Sense::click());
                if ui.is_rect_visible(rect) {
                    let painter = ui.painter_at(rect);
                    if is_selected || response.hovered() {
                        let fill = if is_selected {
                            ui.visuals().selection.bg_fill
                        } else {
                            theme::INSET
                        };
                        painter.rect_filled(rect, 5.0, fill);
                    }
                    let x = |column: usize| {
                        rect.left() + (10.0 + cell * column as f32).min(graph_width - 4.0)
                    };
                    let mid = rect.center().y;
                    for &lane in &row.incoming {
                        painter.line_segment(
                            [pos2(x(lane), rect.top()), pos2(x(lane), mid)],
                            color(lane),
                        );
                    }
                    for &(from, to) in &row.edges {
                        painter
                            .line_segment([pos2(x(from), mid), pos2(x(to), mid + 15.0)], color(to));
                        painter.line_segment(
                            [pos2(x(to), mid + 15.0), pos2(x(to), rect.bottom())],
                            color(to),
                        );
                    }
                    painter.circle_filled(
                        pos2(x(row.column), mid),
                        4.0,
                        COLORS[row.column % COLORS.len()],
                    );

                    let mut left = rect.left() + graph_width;
                    if let Some(texture) = previews.get(&commit.sha) {
                        let size = texture.size_vec2();
                        let scale = (42.0 / size.x).min(38.0 / size.y);
                        let image_rect =
                            Rect::from_center_size(pos2(left + 21.0, mid), size * scale);
                        painter.rect_filled(
                            Rect::from_center_size(pos2(left + 21.0, mid), vec2(42.0, 38.0)),
                            4.0,
                            theme::BASE,
                        );
                        painter.image(
                            texture.id(),
                            image_rect,
                            Rect::from_min_max(pos2(0.0, 0.0), pos2(1.0, 1.0)),
                            Color32::WHITE,
                        );
                        left += 50.0;
                    }
                    let message = first_line(&commit.message);
                    let date = OffsetDateTime::from_unix_timestamp(commit.date)
                        .ok()
                        .and_then(|time| {
                            time.format(format_description!("[year]-[month]-[day]"))
                                .ok()
                        })
                        .unwrap_or_default();
                    painter.text(
                        pos2(left, mid - 9.0),
                        Align2::LEFT_CENTER,
                        message,
                        FontId::proportional(14.0),
                        theme::TEXT,
                    );
                    painter.text(
                        pos2(left, mid + 12.0),
                        Align2::LEFT_CENTER,
                        format!("{}  ·  {}", commit.author, date),
                        FontId::proportional(11.0),
                        theme::MUTED,
                    );
                }
                if response.clicked() {
                    result = Some(Selection {
                        source: Source::Commit(commit.sha.clone()),
                        file: None,
                    });
                }
                response.on_hover_text(commit.message.trim());
            }
        });
    result
}

fn color(lane: usize) -> Stroke {
    Stroke::new(1.5_f32, COLORS[lane % COLORS.len()].gamma_multiply(0.78))
}

fn first_line(message: &str) -> String {
    let line = message.lines().next().unwrap_or_default();
    let mut chars = line.chars();
    let mut text: String = chars.by_ref().take(80).collect();
    if chars.next().is_some() {
        text.push('…');
    }
    text
}
