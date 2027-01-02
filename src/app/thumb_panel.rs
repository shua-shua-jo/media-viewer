//! The thumbnail side panel (docked on the left), its grid mode, and the little tab that brings it
//! back when hidden. The same list drawing is used for the panel and the grid; only the width differs.

use std::path::PathBuf;
use std::time::Duration;

use eframe::egui;

use super::App;
use crate::animation::is_gif;
use crate::config::{HEART_RED, THUMB_PANEL_WIDTH, THUMB_SHARP_DELAY_SECS};
use crate::media::{Kind, Media};
use crate::thumbs::{ThumbCache, sharp_tier};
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

/// The state of the panel and grid, including the thumbnails loaded for them.
pub(super) struct ThumbPanel {
    pub cache: ThumbCache,
    pub mode: ThumbMode,
    /// 0 = small, 1 = medium (default), 2 = large.
    pub size: usize,
    pub cols: usize,
    scroll_y: f32,
    view_h: f32,
    /// The selection the list was last scrolled for; `usize::MAX` forces a re-centre.
    last_index: usize,
    zoom_at: f64,
    /// The first visible item, remembered so a size change can keep the list in place.
    pub anchor: usize,
    pub restore_anchor: Option<usize>,
    /// When the list last moved; sharper thumbnails wait until it has rested.
    scroll_moved_at: f64,
}

impl ThumbPanel {
    pub fn new(ctx: egui::Context) -> Self {
        ThumbPanel {
            cache: ThumbCache::new(ctx),
            mode: ThumbMode::Docked,
            size: 1,
            cols: 1,
            scroll_y: 0.0,
            view_h: 0.0,
            last_index: usize::MAX,
            zoom_at: 0.0,
            anchor: 0,
            restore_anchor: None,
            scroll_moved_at: 0.0,
        }
    }
}

const GAP: f32 = 8.0;
const PAD: f32 = 8.0;
const SCROLLBAR: f32 = 14.0;
/// The three thumbnail sizes, in the order of `ThumbPanel::size` (0, 1, 2).
const SIZE_NAMES: [&str; 3] = ["Small", "Medium", "Large"];
/// Docked panel: how many thumbnails fit across the fixed-width panel at each size.
const DOCKED_COLS: [usize; 3] = [3, 2, 1];
/// Grid: tile width at each size (points). Tiles are 4:3.
const GRID_TILE_W: [f32; 3] = [96.0, 150.0, 220.0];

const SELECT_BLUE: egui::Color32 = egui::Color32::from_rgb(90, 169, 255);
const TILE_BG: egui::Color32 = egui::Color32::from_rgb(42, 46, 53);

impl App {
    /// True while the big photo isn't on screen (grid mode), so nothing needs decoding or playing for it.
    pub(super) fn photo_hidden(&self) -> bool {
        self.thumbs.mode == ThumbMode::Grid && !self.fullscreen
    }

    /// `T`: show or hide the panel (from the grid, go back to the panel).
    pub(super) fn toggle_thumbs(&mut self) {
        self.thumbs.mode = match self.thumbs.mode {
            ThumbMode::Hidden => ThumbMode::Docked,
            ThumbMode::Docked => ThumbMode::Hidden,
            ThumbMode::Grid => ThumbMode::Docked,
        };
        self.thumbs.last_index = usize::MAX; // scroll the selection into view again
    }

    /// Leaves the grid for the default panel, showing the selected photo.
    pub(super) fn open_from_grid(&mut self) {
        self.thumbs.mode = ThumbMode::Docked;
        self.thumbs.last_index = usize::MAX;
    }

    /// Moves the selection by `delta` items (rows are `ThumbPanel::cols` wide) and stops at the ends.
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
        egui::Panel::left("thumb_panel")
            .resizable(false)
            .exact_size(THUMB_PANEL_WIDTH)
            .show(ui, |ui| {
                self.thumb_wheel_zoom(ui);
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
                self.thumb_size_picker(ui);
                ui.separator();

                // The panel's width is fixed, so the tiles share it: 3 across (small), 2 (medium)
                // or 1 (large). This must be worked out only now, after the size may have just
                // changed, so the list is drawn with the new layout in the same frame.
                let cols = DOCKED_COLS[self.thumbs.size];
                let usable = ui.available_width() - PAD - GAP - SCROLLBAR;
                let tile_w = ((usable - (cols - 1) as f32 * GAP) / cols as f32)
                    .floor()
                    .max(40.0);
                self.thumb_list(ui, tile_w, cols);

                if hide {
                    self.thumbs.mode = ThumbMode::Hidden;
                } else if expand {
                    self.thumbs.mode = ThumbMode::Grid;
                    self.thumbs.last_index = usize::MAX;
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
            self.thumb_wheel_zoom(ui);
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
            self.thumb_size_picker(ui);
            ui.separator();

            let tile_w = GRID_TILE_W[self.thumbs.size];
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

    /// Ctrl + mouse wheel over the panel (or the grid) steps the thumbnail size.
    fn thumb_wheel_zoom(&mut self, ui: &mut egui::Ui) {
        if !ui.ui_contains_pointer() {
            return;
        }
        let (zoom, now) = ui.input(|i| (i.zoom_delta(), i.time));
        if (zoom - 1.0).abs() > 0.01 && now - self.thumbs.zoom_at > 0.2 {
            let size = if zoom > 1.0 {
                (self.thumbs.size + 1).min(2)
            } else {
                self.thumbs.size.saturating_sub(1)
            };
            self.apply_thumb_size(size, now);
            self.thumbs.zoom_at = now;
        }
    }

    /// The size menu (Small / Medium / Large), shared by the panel and the grid.
    fn thumb_size_picker(&mut self, ui: &mut egui::Ui) {
        let mut chosen = self.thumbs.size;
        ui.horizontal(|ui| {
            ui.label("Size");
            egui::ComboBox::from_id_salt("thumb_size")
                .selected_text(SIZE_NAMES[chosen])
                .show_ui(ui, |ui| {
                    for (i, name) in SIZE_NAMES.iter().enumerate() {
                        ui.selectable_value(&mut chosen, i, *name);
                    }
                })
                .response
                .on_hover_text("Thumbnail size (or Ctrl + mouse wheel)");
        });
        if chosen != self.thumbs.size {
            let now = ui.input(|i| i.time);
            self.apply_thumb_size(chosen, now);
        }
    }

    /// Switches to a new thumbnail size, remembering the first visible item so the list stays
    /// where it was instead of jumping to wherever the old scroll position now points.
    pub(super) fn apply_thumb_size(&mut self, size: usize, now: f64) {
        if size == self.thumbs.size {
            return;
        }
        self.thumbs.restore_anchor = Some(self.thumbs.anchor);
        self.thumbs.size = size;
        self.thumbs.scroll_moved_at = now; // sharper thumbnails wait until things settle
    }

    /// Draws the scrolling list of tiles, `cols` per row. Clicking a tile selects it. Returns the
    /// index of a tile that was double-clicked, if any.
    fn thumb_list(&mut self, ui: &mut egui::Ui, tile_w: f32, cols: usize) -> Option<usize> {
        let cols = cols.max(1);
        let tile_h = (tile_w * 0.75).round();
        let n = self.items.len();
        let rows = n.div_ceil(cols);
        self.thumbs.cols = cols;

        ui.spacing_mut().item_spacing = egui::vec2(GAP, GAP);
        let row_stride = tile_h + GAP;
        let mut area = egui::ScrollArea::vertical().auto_shrink([false, false]);

        if let Some(anchor) = self.thumbs.restore_anchor.take() {
            // The size just changed: keep the same photos at the top instead of the same pixel offset.
            area = area.vertical_scroll_offset((anchor / cols) as f32 * row_stride);
            self.thumbs.last_index = self.index; // don't also re-centre on the selection this frame
        } else if self.thumbs.last_index != self.index {
            // When the selection changes (arrow keys, slideshow, ...), bring it into view.
            let top = (self.index / cols) as f32 * row_stride;
            let bottom = top + tile_h;
            let (y, h) = (self.thumbs.scroll_y, self.thumbs.view_h);
            if self.thumbs.last_index == usize::MAX || top < y || bottom > y + h {
                area = area.vertical_scroll_offset((top - (h - tile_h) / 2.0).max(0.0));
            }
            self.thumbs.last_index = self.index;
        }

        let ctx = ui.ctx().clone();

        // Sharper thumbnails (for large tiles / high-DPI screens) wait until scrolling has rested.
        let now = ui.input(|i| i.time);
        let tier = sharp_tier(tile_w * ctx.pixels_per_point());
        let resting = now - self.thumbs.scroll_moved_at > THUMB_SHARP_DELAY_SECS;
        if tier > 0 && !resting {
            let left = THUMB_SHARP_DELAY_SECS - (now - self.thumbs.scroll_moved_at);
            ctx.request_repaint_after(Duration::from_secs_f64(left.max(0.01) + 0.02));
        }

        let items = &self.items;
        let thumbs = &mut self.thumbs.cache;
        let favs = &self.favs;
        let folder = &self.folder;
        let selected = self.index;
        let mut clicked: Option<usize> = None;
        let mut opened: Option<usize> = None;
        let mut first_visible = 0;

        // Only the rows on screen are built: a folder of 100,000 photos costs the same as one of 100.
        let output = area.show_rows(ui, tile_h, rows, |ui, range| {
            let first = range.start * cols;
            let last = (range.end * cols).min(n);
            let before = first.saturating_sub(cols);
            let after = (last + cols).min(n);

            // Visible tiles first, then one row either side so scrolling feels instant.
            first_visible = first;
            let near: Vec<PathBuf> = (first..last)
                .chain(before..first)
                .chain(last..after)
                .filter(|&i| has_picture(&items[i].kind))
                .map(|i| items[i].path.clone())
                .collect();
            let visible: Vec<PathBuf> = (first..last)
                .filter(|&i| has_picture(&items[i].kind))
                .map(|i| items[i].path.clone())
                .collect();
            let sharp = if tier > 0 && resting {
                Some((tier, visible.as_slice()))
            } else {
                None
            };
            thumbs.request(&ctx, &near, sharp);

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
                        let tex = thumbs.get(&media.path, tier);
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

        let y = output.state.clamped_offset().y;
        if (y - self.thumbs.scroll_y).abs() > 0.5 {
            self.thumbs.scroll_moved_at = now; // still scrolling
        }
        self.thumbs.scroll_y = y;
        self.thumbs.view_h = output.inner_rect.height();
        self.thumbs.anchor = first_visible;
        if let Some(i) = clicked {
            self.index = i;
        }
        opened
    }
}

/// Whether this kind of file can have a picture in its tile.
fn has_picture(kind: &Kind) -> bool {
    *kind == Kind::Image || cfg!(feature = "video")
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
    let size = tex.resolution_vec2();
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
            let c = rect.center();
            let mut s = h * 0.18;
            if let Some(tex) = tex {
                paint_cover(painter, rect, tex);
                // A smaller symbol on a dark disc, so it shows on any picture.
                s = h * 0.11;
                painter.circle_filled(c, s * 1.9, egui::Color32::from_black_alpha(150));
            }
            painter.add(egui::Shape::convex_polygon(
                vec![
                    c + egui::vec2(-s * 0.6, -s),
                    c + egui::vec2(-s * 0.6, s),
                    c + egui::vec2(s * 1.1, 0.0),
                ],
                egui::Color32::from_gray(220),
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
