use std::collections::HashMap;

use egui::{pos2, vec2, Align2, Color32, FontId, Rect, Sense, Stroke, TextureHandle, Ui};
use time::{macros::format_description, OffsetDateTime};

use crate::{
    history_state::{Search, SEARCH_ID},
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

#[derive(Default)]
pub struct Response {
    pub clicked: Option<(String, bool)>,
    pub search_changed: bool,
}

pub fn show(
    ui: &mut Ui,
    repo: &Snapshot,
    previews: &HashMap<String, TextureHandle>,
    selected: Option<&Selection>,
    search: &mut Search,
    thumbnail_size: u32,
) -> Response {
    let mut result = Response::default();
    theme::heading(ui, "History", None);
    ui.horizontal(|ui| {
        let search_box = egui::TextEdit::singleline(&mut search.query)
            .id(egui::Id::new(SEARCH_ID))
            .hint_text("Search messages, authors, or paths")
            .desired_width((ui.available_width() - 36.0).max(40.0));
        result.search_changed = ui.add(search_box).changed();
        if ui
            .add_enabled(!search.query.is_empty(), egui::Button::new("×"))
            .on_hover_text("Clear search")
            .clicked()
        {
            search.query.clear();
            result.search_changed = true;
        }
    });
    let query = search.query.trim();
    let filter = if crate::history_state::is_path_query(query) {
        query.to_owned()
    } else {
        query.to_lowercase()
    };
    let count = repo
        .commits
        .iter()
        .filter(|commit| search.matches(commit, &filter))
        .count();
    if !query.is_empty() {
        ui.label(format!("{count} / {} commits", repo.commits.len()));
        if search.pending {
            ui.spinner();
        }
        if let Some(error) = &search.error {
            ui.label(egui::RichText::new(error).color(theme::RED));
        }
    }

    if repo.commits.is_empty() {
        theme::empty(ui, "Commits will appear here.");
        return result;
    }
    ui.add_space(6.0);

    let width = ui.available_width();
    let cell = 11.0;
    let thumbnail = (thumbnail_size as f32 * 0.65).clamp(38.0, (width * 0.32).clamp(38.0, 110.0));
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
    egui::ScrollArea::vertical()
        .id_salt("history-scroll")
        .auto_shrink([false; 2])
        .show(ui, |ui| {
            ui.spacing_mut().item_spacing.y = 0.0;
            for row in &repo.graph.rows {
                let commit = &repo.commits[row.commit];
                if !search.matches(commit, &filter) {
                    continue;
                }
                let is_selected = selected.is_some_and(|selection| match &selection.source {
                    Source::Commit(sha) => *sha == commit.sha,
                    Source::Compare(pair) => pair.before == commit.sha || pair.after == commit.sha,
                    _ => false,
                });
                let (rect, response) = ui.allocate_exact_size(
                    vec2(ui.available_width(), (thumbnail + 16.0).max(58.0)),
                    Sense::click(),
                );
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
                    for &lane in row.incoming.iter().filter(|_| query.is_empty()) {
                        painter.line_segment(
                            [pos2(x(lane), rect.top()), pos2(x(lane), mid)],
                            color(lane),
                        );
                    }
                    for &(from, to) in row.edges.iter().filter(|_| query.is_empty()) {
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
                        let scale = (thumbnail / size.x).min(thumbnail / size.y);
                        let image_rect =
                            Rect::from_center_size(pos2(left + thumbnail * 0.5, mid), size * scale);
                        painter.rect_filled(
                            Rect::from_center_size(
                                pos2(left + thumbnail * 0.5, mid),
                                vec2(thumbnail, thumbnail),
                            ),
                            4.0,
                            theme::BASE,
                        );
                        painter.image(
                            texture.id(),
                            image_rect,
                            Rect::from_min_max(pos2(0.0, 0.0), pos2(1.0, 1.0)),
                            Color32::WHITE,
                        );
                        left += thumbnail + 8.0;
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
                    let modified = ui.input(|input| input.modifiers.command);
                    result.clicked = Some((commit.sha.clone(), modified));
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
