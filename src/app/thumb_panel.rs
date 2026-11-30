//! The thumbnail side panel (docked on the left), its grid mode, and the little tab that brings it
//! back when hidden. The same list drawing is used for the panel and the grid; only the width differs.

use std::path::PathBuf;

use eframe::egui;

use super::App;
use crate::animation::is_gif;
use crate::config::HEART_RED;
use crate::media::{Kind, Media};
use crate::widgets::{Glyph, draw_heart, glyph_button};

#[derive(Clone, Copy, PartialEq, Eq, Debug)]
pub(super) enum ThumbMode {
    /// A narrow panel on the left of the photo (the default).
    Docked,
    /// Picture only; a small tab on the left edge brings the panel back.
    Hidden,
    /// The panel fills the window, as a grid, instead of the photo.
    Grid,
}

const GAP: f32 = 8.0;
const PAD: f32 = 8.0;
const SCROLLBAR: f32 = 14.0;
/// Tile widths for the three sizes (small, medium, large). Tiles are 4:3.
const DOCKED_TILE_W: [f32; 3] = [64.0, 144.0, 236.0];
const GRID_TILE_W: [f32; 3] = [96.0, 150.0, 220.0];

const SELECT_BLUE: egui::Color32 = egui::Color32::from_rgb(90, 169, 255);
const TILE_BG: egui::Color32 = egui::Color32::from_rgb(42, 46, 53);

impl App {
    /// True while the big photo isn't on screen (grid mode), so nothing needs decoding or playing for it.
    pub(super) fn photo_hidden(&self) -> bool {
        self.thumb_mode == ThumbMode::Grid && !self.fullscreen
    }

    /// `T`: show or hide the panel (from the grid, go back to the panel).
    pub(super) fn toggle_thumbs(&mut self) {
        self.thumb_mode = match self.thumb_mode {
            ThumbMode::Hidden => ThumbMode::Docked,
            ThumbMode::Docked => ThumbMode::Hidden,
            ThumbMode::Grid => ThumbMode::Docked,
        };
        self.thumb_last_index = usize::MAX; // scroll the selection into view again
    }

    /// Leaves the grid for the default panel, showing the selected photo.
    pub(super) fn open_from_grid(&mut self) {
        self.thumb_mode = ThumbMode::Docked;
        self.thumb_last_index = usize::MAX;
    }

    /// Moves the selection by `delta` items (rows are `thumb_cols` wide) and stops at the ends.
    pub(super) fn move_selection(&mut self, delta: isize) {
        if self.items.is_empty() {
            return;
        }
        let last = self.items.len() as isize - 1;
        self.index = (self.index as isize + delta).clamp(0, last) as usize;
    }

    // -----------------------------------------------------------------------------------------
    // Docked panel
    // -----------------------------------------------------------------------------------------

    pub(super) fn show_thumb_dock(&mut self, ui: &mut egui::Ui) {
        let tile_w = DOCKED_TILE_W[self.thumb_size];
        let cols = if self.thumb_size == 0 { 2 } else { 1 };
        let width = cols as f32 * tile_w + (cols - 1) as f32 * GAP + 2.0 * PAD + GAP + SCROLLBAR;

        egui::Panel::left("thumb_panel")
            .resizable(false)
            .exact_size(width)
            .show(ui, |ui| {
                let mut hide = false;
                let mut expand = false;
                ui.horizontal(|ui| {
                    ui.label(egui::RichText::new("Thumbnails").weak());
                    ui.with_layout(egui::Layout::right_to_left(egui::Align::Center), |ui| {
                        if glyph_button(ui, Glyph::ChevronLeft, "Hide thumbnails (T)").clicked() {
                            hide = true;
                        }
                        if glyph_button(ui, Glyph::Expand, "Expand to a grid").clicked() {
                            expand = true;
                        }
                    });
                });
                self.thumb_size_slider(ui);
                ui.separator();
                self.thumb_list(ui, tile_w, cols);

                if hide {
                    self.thumb_mode = ThumbMode::Hidden;
                } else if expand {
                    self.thumb_mode = ThumbMode::Grid;
                    self.thumb_last_index = usize::MAX;
                }
            });
    }

    /// The little tab on the left edge that shows the panel again.
    pub(super) fn show_thumb_tab(&mut self, ui: &mut egui::Ui) {
        egui::Panel::left("thumb_tab")
            .resizable(false)
            .exact_size(30.0)
            .show(ui, |ui| {
                ui.add_space((ui.available_height() / 2.0 - 16.0).max(0.0));
                if glyph_button(ui, Glyph::ChevronRight, "Show thumbnails (T)").clicked() {
                    self.toggle_thumbs();
                }
            });
    }

    // -----------------------------------------------------------------------------------------
    // Grid
    // -----------------------------------------------------------------------------------------

    pub(super) fn show_thumb_grid(&mut self, ui: &mut egui::Ui) {
        egui::CentralPanel::default().show(ui, |ui| {
            let mut restore = false;
            ui.horizontal(|ui| {
                ui.label(
                    egui::RichText::new(format!("Thumbnails · {} items", self.items.len())).weak(),
                );
                ui.with_layout(egui::Layout::right_to_left(egui::Align::Center), |ui| {
                    if glyph_button(ui, Glyph::Restore, "Back to the side panel (Esc)").clicked() {
                        restore = true;
                    }
                });
            });
            self.thumb_size_slider(ui);
            ui.separator();

            let tile_w = GRID_TILE_W[self.thumb_size];
            let usable = ui.available_width() - 2.0 * PAD - SCROLLBAR;
            let cols = (((usable + GAP) / (tile_w + GAP)).floor() as usize).max(1);
            let opened = self.thumb_list(ui, tile_w, cols);

            if restore || opened.is_some() {
                self.open_from_grid();
            }
        });
    }

    // -----------------------------------------------------------------------------------------
    // Shared pieces
    // -----------------------------------------------------------------------------------------

    /// The size slider (small / medium / large), shared by the panel and the grid.
    fn thumb_size_slider(&mut self, ui: &mut egui::Ui) {
        let before = self.thumb_size;
        ui.horizontal(|ui| {
            ui.label("S");
            ui.spacing_mut().slider_width = (ui.available_width() - 28.0).clamp(40.0, 220.0);
            ui.add(egui::Slider::new(&mut self.thumb_size, 0..=2).show_value(false))
                .on_hover_text("Thumbnail size (or Ctrl + mouse wheel)");
            ui.label("L");
        });
        if self.thumb_size != before {
            self.thumb_last_index = usize::MAX;
        }
    }

    /// Draws the scrolling list of tiles, `cols` per row. Clicking a tile selects it. Returns the
    /// index of a tile that was double-clicked, if any.
    fn thumb_list(&mut self, ui: &mut egui::Ui, tile_w: f32, cols: usize) -> Option<usize> {
        let cols = cols.max(1);
        let tile_h = (tile_w * 0.75).round();
        let n = self.items.len();
        let rows = n.div_ceil(cols);
        self.thumb_cols = cols;

        // Ctrl + mouse wheel over the list steps the thumbnail size.
        if ui.ui_contains_pointer() {
            let (zoom, now) = ui.input(|i| (i.zoom_delta(), i.time));
            if (zoom - 1.0).abs() > 0.01 && now - self.thumb_zoom_at > 0.2 {
                self.thumb_size = if zoom > 1.0 {
                    (self.thumb_size + 1).min(2)
                } else {
                    self.thumb_size.saturating_sub(1)
                };
                self.thumb_zoom_at = now;
                self.thumb_last_index = usize::MAX;
            }
        }

        ui.spacing_mut().item_spacing = egui::vec2(GAP, GAP);
        let row_stride = tile_h + GAP;
        let mut area = egui::ScrollArea::vertical().auto_shrink([false, false]);

        // When the selection changes (arrow keys, slideshow, ...), bring it into view.
        if self.thumb_last_index != self.index {
            let top = (self.index / cols) as f32 * row_stride;
            let bottom = top + tile_h;
            let (y, h) = (self.thumb_scroll_y, self.thumb_view_h);
            if self.thumb_last_index == usize::MAX || top < y || bottom > y + h {
                area = area.vertical_scroll_offset((top - (h - tile_h) / 2.0).max(0.0));
            }
            self.thumb_last_index = self.index;
        }

        let ctx = ui.ctx().clone();
        let items = &self.items;
        let thumbs = &mut self.thumbs;
        let favs = &self.favs;
        let folder = &self.folder;
        let selected = self.index;
        let mut clicked: Option<usize> = None;
        let mut opened: Option<usize> = None;

        // Only the rows on screen are built: a folder of 100,000 photos costs the same as one of 100.
        let output = area.show_rows(ui, tile_h, rows, |ui, range| {
            let first = range.start * cols;
            let last = (range.end * cols).min(n);
            let before = first.saturating_sub(cols);
            let after = (last + cols).min(n);

            // Visible tiles first, then one row either side so scrolling feels instant.
            let wanted: Vec<PathBuf> = (first..last)
                .chain(before..first)
                .chain(last..after)
                .filter(|&i| items[i].kind == Kind::Image)
                .map(|i| items[i].path.clone())
                .collect();
            thumbs.request(&ctx, &wanted);

            for row in range {
                ui.horizontal(|ui| {
                    ui.add_space(PAD);
                    for col in 0..cols {
                        let i = row * cols + col;
                        if i >= n {
                            break;
                        }
                        let media = &items[i];
                        let rel = match folder {
                            Some(f) => media.path.strip_prefix(f).unwrap_or(&media.path),
                            None => media.path.as_path(),
                        };
                        let tex = thumbs.get(&media.path);
                        let resp = draw_tile(
                            ui,
                            media,
                            tile_w,
                            tile_h,
                            i == selected,
                            favs.contains(rel),
                            tex,
                        );
                        if resp.clicked() {
                            clicked = Some(i);
                        }
                        if resp.double_clicked() {
                            opened = Some(i);
                        }
                    }
                });
            }
        });

        self.thumb_scroll_y = output.state.clamped_offset().y;
        self.thumb_view_h = output.inner_rect.height();
        if let Some(i) = clicked {
            self.index = i;
        }
        opened
    }
}

fn fill_rect(painter: &egui::Painter, rect: egui::Rect, color: egui::Color32) {
    painter.add(egui::Shape::convex_polygon(
        vec![
            rect.left_top(),
            rect.right_top(),
            rect.right_bottom(),
            rect.left_bottom(),
        ],
        color,
        egui::Stroke::NONE,
    ));
}

/// Draws the photo filling the tile, cropping the edges that don't fit.
fn paint_cover(painter: &egui::Painter, rect: egui::Rect, tex: &egui::TextureHandle) {
    let size = tex.size_vec2();
    let tex_aspect = size.x / size.y;
    let tile_aspect = rect.width() / rect.height();
    let (u0, u1, v0, v1) = if tex_aspect > tile_aspect {
        let w = tile_aspect / tex_aspect;
        ((1.0 - w) / 2.0, (1.0 + w) / 2.0, 0.0, 1.0)
    } else {
        let h = tex_aspect / tile_aspect;
        (0.0, 1.0, (1.0 - h) / 2.0, (1.0 + h) / 2.0)
    };
    let uv = egui::Rect::from_min_max(egui::pos2(u0, v0), egui::pos2(u1, v1));
    painter.image(tex.id(), rect, uv, egui::Color32::WHITE);
}

fn draw_tile(
    ui: &mut egui::Ui,
    media: &Media,
    w: f32,
    h: f32,
    selected: bool,
    favorite: bool,
    tex: Option<&egui::TextureHandle>,
) -> egui::Response {
    let (rect, response) = ui.allocate_exact_size(egui::vec2(w, h), egui::Sense::click());
    let painter = ui.painter();
    let small = w < 80.0;

    if selected {
        fill_rect(painter, rect.expand(3.0), SELECT_BLUE);
    }
    fill_rect(painter, rect, TILE_BG);

    match media.kind {
        Kind::Image => {
            if let Some(tex) = tex {
                paint_cover(painter, rect, tex);
            }
            if is_gif(&media.path) && !small {
                let tag = egui::Rect::from_min_size(
                    rect.left_bottom() + egui::vec2(4.0, -18.0),
                    egui::vec2(26.0, 14.0),
                );
                fill_rect(painter, tag, egui::Color32::from_black_alpha(200));
                painter.text(
                    tag.center(),
                    egui::Align2::CENTER_CENTER,
                    "GIF",
                    egui::FontId::proportional(10.0),
                    egui::Color32::WHITE,
                );
            }
        }
        Kind::Video => {
            // A plain play symbol: videos get no picture in the normal build.
            let s = h * 0.18;
            let c = rect.center();
            painter.add(egui::Shape::convex_polygon(
                vec![
                    c + egui::vec2(-s * 0.6, -s),
                    c + egui::vec2(-s * 0.6, s),
                    c + egui::vec2(s * 1.1, 0.0),
                ],
                egui::Color32::from_gray(190),
                egui::Stroke::NONE,
            ));
        }
    }

    if favorite {
        let (radius, d) = if small { (7.0, 2.6) } else { (9.0, 3.4) };
        let center = rect.right_top() + egui::vec2(-(radius + 2.0), radius + 2.0);
        painter.circle_filled(center, radius, egui::Color32::from_black_alpha(190));
        draw_heart(painter, center, d, HEART_RED);
    }
    response
}
