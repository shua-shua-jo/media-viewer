//! Reusable drawing code: the zoomable image area and the heart button.

use eframe::egui;
use std::f32::consts::{FRAC_PI_2, TAU};
use std::time::Duration;

use crate::config::{
    BUSY_DOTS, BUSY_SECS_PER_TURN, HEART_RED, LOADER_FRAME_MS, LOADER_MOUNTAIN_SECS,
    LOADER_SUN_SECS, MAX_ZOOM, MIN_ZOOM, SCROLL_ZOOM_SPEED,
};

/// Draws the image filling the available area with zoom (mouse wheel / pinch), drag-to-pan and
/// double-click-to-reset. Zooming only changes how the already-uploaded texture is drawn on the GPU,
/// so it costs essentially nothing.
pub fn draw_zoomable(
    ui: &mut egui::Ui,
    tex: &egui::TextureHandle,
    zoom: &mut f32,
    prev_zoom: &mut f32,
    pan: &mut egui::Vec2,
) {
    let (rect, resp) = ui.allocate_exact_size(ui.available_size(), egui::Sense::click_and_drag());
    let tex_size = tex.resolution_vec2();
    // Scale that makes the whole image fit (never enlarges small images past 100% when "fit").
    let fit = (rect.width() / tex_size.x)
        .min(rect.height() / tex_size.y)
        .min(1.0);

    // The toolbar slider/buttons changed the zoom: keep the middle of the view where it was.
    if (*zoom - *prev_zoom).abs() > f32::EPSILON && *prev_zoom > 0.0 {
        *pan *= *zoom / *prev_zoom;
    }

    // Mouse wheel / trackpad pinch: zoom towards the cursor.
    if resp.hovered() {
        let (scroll, pinch, pointer) = ui.input(|i| {
            (
                i.smooth_scroll_delta.y,
                i.zoom_delta(),
                i.pointer.hover_pos(),
            )
        });
        let factor = pinch * (scroll * SCROLL_ZOOM_SPEED).exp();
        if (factor - 1.0).abs() > 1e-4 {
            let new_zoom = (*zoom * factor).clamp(MIN_ZOOM, MAX_ZOOM);
            let ratio = new_zoom / *zoom;
            if let Some(p) = pointer {
                let center = rect.center() + *pan;
                let new_center = p - (p - center) * ratio;
                *pan = new_center - rect.center();
            }
            *zoom = new_zoom;
        }
    }

    if resp.dragged() {
        *pan += resp.drag_delta();
    }
    if resp.double_clicked() {
        *zoom = 1.0;
        *pan = egui::Vec2::ZERO;
    }

    // Keep the image from being dragged away; when it's smaller than the view it stays centered.
    let size = tex_size * fit * *zoom;
    let max_pan = ((size - rect.size()) * 0.5).max(egui::Vec2::ZERO);
    pan.x = pan.x.clamp(-max_pan.x, max_pan.x);
    pan.y = pan.y.clamp(-max_pan.y, max_pan.y);
    *prev_zoom = *zoom;

    if resp.dragged() {
        ui.ctx().set_cursor_icon(egui::CursorIcon::Grabbing);
    } else if resp.hovered() && (max_pan.x > 0.0 || max_pan.y > 0.0) {
        ui.ctx().set_cursor_icon(egui::CursorIcon::Grab);
    }

    let image_rect = egui::Rect::from_center_size(rect.center() + *pan, size);
    let full_uv = egui::Rect::from_min_max(egui::pos2(0.0, 0.0), egui::pos2(1.0, 1.0));
    ui.painter_at(rect)
        .image(tex.id(), image_rect, full_uv, egui::Color32::WHITE);
}

/// Draws a heart (a rotated square plus two circles) centered on `center`. `d` is the square's half-diagonal.
pub(crate) fn draw_heart(
    painter: &egui::Painter,
    center: egui::Pos2,
    d: f32,
    color: egui::Color32,
) {
    let cx = center.x;
    let cy = center.y + 0.1 * d; // shift so the whole heart is vertically centered
    let diamond = vec![
        egui::pos2(cx, cy - d),
        egui::pos2(cx + d, cy),
        egui::pos2(cx, cy + d),
        egui::pos2(cx - d, cy),
    ];
    painter.add(egui::Shape::convex_polygon(
        diamond,
        color,
        egui::Stroke::NONE,
    ));
    let r = d * std::f32::consts::FRAC_1_SQRT_2;
    painter.circle_filled(egui::pos2(cx - d / 2.0, cy - d / 2.0), r, color);
    painter.circle_filled(egui::pos2(cx + d / 2.0, cy - d / 2.0), r, color);
}

/// A clickable heart: hollow outline when `filled` is false, solid light red when true.
pub fn heart_button(ui: &mut egui::Ui, filled: bool) -> egui::Response {
    let d = 7.0_f32;
    let size = egui::vec2(2.414 * d + 10.0, 2.207 * d + 8.0);
    let (rect, response) = ui.allocate_exact_size(size, egui::Sense::click());

    if ui.is_rect_visible(rect) {
        let scale = if response.hovered() { 1.1 } else { 1.0 };
        let painter = ui.painter();
        if filled {
            draw_heart(painter, rect.center(), d * scale, HEART_RED);
        } else {
            // Hollow look: outline-colored heart with a smaller background-colored heart on top.
            let outline = ui.visuals().widgets.inactive.fg_stroke.color;
            draw_heart(painter, rect.center(), d * scale, outline);
            draw_heart(
                painter,
                rect.center(),
                d * scale * 0.72,
                ui.visuals().panel_fill,
            );
        }
    }
    response
}

#[derive(Clone, Copy)]
pub enum Arrow {
    Left,
    Right,
}

/// A normal button with a solid triangle drawn on it. The triangle is painted with shapes instead of
/// a text character, so it never turns into a colored emoji and looks the same on every system.
pub fn arrow_button(ui: &mut egui::Ui, arrow: Arrow, tooltip: &str) -> egui::Response {
    let response = ui.add(egui::Button::new("").min_size(egui::vec2(28.0, 0.0)));

    let c = response.rect.center();
    let s = 5.0; // triangle size
    let points = match arrow {
        Arrow::Left => vec![
            egui::pos2(c.x + s * 0.6, c.y - s),
            egui::pos2(c.x + s * 0.6, c.y + s),
            egui::pos2(c.x - s, c.y),
        ],
        Arrow::Right => vec![
            egui::pos2(c.x - s * 0.6, c.y - s),
            egui::pos2(c.x - s * 0.6, c.y + s),
            egui::pos2(c.x + s, c.y),
        ],
    };
    let color = ui.style().interact(&response).fg_stroke.color;
    ui.painter().add(egui::Shape::convex_polygon(
        points,
        color,
        egui::Stroke::NONE,
    ));

    response.on_hover_text(tooltip)
}

#[derive(Clone, Copy)]
pub enum Glyph {
    ChevronLeft,
    ChevronRight,
    /// Two corner brackets pointing outwards ("make bigger").
    Expand,
    /// Two corner brackets pointing inwards ("make smaller").
    Restore,
}

/// A small button with a symbol drawn from line segments, so it needs no font or emoji.
pub fn glyph_button(ui: &mut egui::Ui, glyph: Glyph, tooltip: &str) -> egui::Response {
    let response = ui.add(egui::Button::new("").min_size(egui::vec2(26.0, 22.0)));
    let c = response.rect.center();
    let color = ui.style().interact(&response).fg_stroke.color;
    let stroke = egui::Stroke::new(1.6, color);
    let painter = ui.painter();
    let p = |dx: f32, dy: f32| egui::pos2(c.x + dx, c.y + dy);
    let line = |a: egui::Pos2, b: egui::Pos2| painter.line_segment([a, b], stroke);

    match glyph {
        Glyph::ChevronLeft => {
            line(p(2.5, -5.0), p(-2.5, 0.0));
            line(p(-2.5, 0.0), p(2.5, 5.0));
        }
        Glyph::ChevronRight => {
            line(p(-2.5, -5.0), p(2.5, 0.0));
            line(p(2.5, 0.0), p(-2.5, 5.0));
        }
        Glyph::Expand => {
            line(p(1.0, -5.0), p(5.0, -5.0));
            line(p(5.0, -5.0), p(5.0, -1.0));
            line(p(5.0, -5.0), p(0.5, -0.5));
            line(p(-1.0, 5.0), p(-5.0, 5.0));
            line(p(-5.0, 5.0), p(-5.0, 1.0));
            line(p(-5.0, 5.0), p(-0.5, 0.5));
        }
        Glyph::Restore => {
            line(p(0.5, -5.0), p(0.5, -0.5));
            line(p(0.5, -0.5), p(5.0, -0.5));
            line(p(0.5, -0.5), p(5.0, -5.0));
            line(p(-0.5, 5.0), p(-0.5, 0.5));
            line(p(-0.5, 0.5), p(-5.0, 0.5));
            line(p(-0.5, 0.5), p(-5.0, 5.0));
        }
    }
    response.on_hover_text(tooltip)
}
/// Where the sun is, in the loader's 8x8 drawing units, `time` seconds in: it sweeps left and
/// right and rides higher in the middle of the sky than at the ends.
pub(crate) fn loader_sun(time: f64) -> (f32, f32) {
    let s = ((time / LOADER_SUN_SECS) * std::f64::consts::TAU).sin() as f32;
    (4.0 + 3.0 * s, 1.7 + 1.3 * s * s)
}

/// A repeating swing from 0 up to 1 and back, one turn per `period` seconds. It is 0 when
/// `time + shift` is a whole number of periods, and 1 half a period later.
pub(crate) fn loader_bob(time: f64, period: f64, shift: f64) -> f32 {
    let phase = ((time + shift) / period).rem_euclid(1.0);
    ((1.0 - (phase * std::f64::consts::TAU).cos()) / 2.0) as f32
}

struct LoaderPalette {
    sky: egui::Color32,
    sun: egui::Color32,
    back: egui::Color32,
    front: egui::Color32,
}

fn loader_palette(dark: bool) -> LoaderPalette {
    let sun = egui::Color32::from_rgb(255, 190, 95);
    if dark {
        LoaderPalette {
            sky: egui::Color32::from_rgb(30, 36, 48),
            sun,
            back: egui::Color32::from_rgb(88, 112, 144),
            front: egui::Color32::from_rgb(56, 72, 104),
        }
    } else {
        LoaderPalette {
            sky: egui::Color32::from_rgb(226, 236, 246),
            sun,
            back: egui::Color32::from_rgb(143, 168, 198),
            front: egui::Color32::from_rgb(90, 112, 150),
        }
    }
}

/// A small landscape scene: a sun sweeping across the sky behind two hills that bob up and
/// down out of step. Meant for empty areas (about 40 px and up); it repaints only while visible.
pub fn landscape_loader(ui: &mut egui::Ui, size: f32) -> egui::Response {
    let (rect, response) = ui.allocate_exact_size(egui::Vec2::splat(size), egui::Sense::hover());
    if !ui.is_rect_visible(rect) {
        return response;
    }

    let time = ui.input(|i| i.time);
    let colors = loader_palette(ui.visuals().dark_mode);
    let painter = ui.painter().with_clip_rect(rect);

    // Our 8x8 drawing units, in screen points.
    let unit = size / 8.0;
    let point = |x: f32, y: f32| rect.min + egui::vec2(x, y) * unit;

    painter.rect_filled(rect, 0.0, colors.sky);

    let (sun_x, sun_y) = loader_sun(time);
    painter.circle_filled(point(sun_x, sun_y), 0.65 * unit, colors.sun);

    // A hill spans the full width; `offset` slides it down (and the frame clips what falls out).
    let hill =
        |edge_left: f32, peak: (f32, f32), edge_right: f32, offset: f32, color: egui::Color32| {
            painter.add(egui::Shape::convex_polygon(
                vec![
                    point(0.0, edge_left + offset),
                    point(peak.0, peak.1 + offset),
                    point(8.0, edge_right + offset),
                    point(8.0, 8.0 + offset),
                    point(0.0, 8.0 + offset),
                ],
                color,
                egui::Stroke::NONE,
            ));
        };
    let back_offset = loader_bob(time, LOADER_MOUNTAIN_SECS, 0.0) * 2.0;
    let front_offset = loader_bob(time, LOADER_MOUNTAIN_SECS, 0.25) * 2.0;
    hill(6.5, (3.7, 3.8), 6.6, back_offset, colors.back);
    hill(7.0, (4.8, 4.6), 7.0, front_offset, colors.front);

    painter.rect_stroke(
        rect,
        0.0,
        egui::Stroke::new(1.0, ui.visuals().widgets.noninteractive.bg_stroke.color),
        egui::StrokeKind::Inside,
    );

    ui.ctx()
        .request_repaint_after(Duration::from_millis(LOADER_FRAME_MS));
    response
}

/// A loader with a line of text under it, centred in the space available (for empty areas).
pub fn loading_message(ui: &mut egui::Ui, text: &str) {
    const BLOCK_HEIGHT: f32 = 84.0; // scene + gap + one line of text, roughly
    ui.vertical_centered(|ui| {
        ui.add_space(((ui.available_height() - BLOCK_HEIGHT) / 2.0).max(0.0));
        landscape_loader(ui, 56.0);
        ui.add_space(8.0);
        ui.label(text);
    });
}

/// How bright the dot at `slot` (0..1 around the ring) is while the lead dot is at `head` (0..1):
/// 1.0 at the head, fading steadily to nearly 0.0 just ahead of it (the dot that left the longest ago).
pub(crate) fn trail_strength(head: f32, slot: f32) -> f32 {
    1.0 - (head - slot).rem_euclid(1.0)
}

/// A small "busy" indicator: dots orbit a ring, fading behind the lead dot.
/// It keeps the UI repainting, so only call it while something is actually loading.
pub fn busy_indicator(ui: &mut egui::Ui, diameter: f32) -> egui::Response {
    let (rect, response) =
        ui.allocate_exact_size(egui::Vec2::splat(diameter), egui::Sense::hover());
    if ui.is_rect_visible(rect) {
        let time = ui.input(|i| i.time);
        let head = (time / BUSY_SECS_PER_TURN).fract() as f32;
        let color = ui.visuals().text_color();
        let ring = diameter * 0.4; // radius of the ring the dots sit on
        let dot = (diameter * 0.09).max(1.0); // radius of the biggest dot

        for k in 0..BUSY_DOTS {
            let slot = k as f32 / BUSY_DOTS as f32;
            let strength = trail_strength(head, slot);
            let angle = slot * TAU - FRAC_PI_2; // start at the top and go clockwise
            let pos = rect.center() + ring * egui::Vec2::angled(angle);
            ui.painter().circle_filled(
                pos,
                dot * (0.5 + 0.5 * strength),
                color.gamma_multiply(0.15 + 0.85 * strength * strength),
            );
        }
        ui.ctx().request_repaint();
    }
    response
}

#[cfg(feature = "video")]
/// A button with a loudspeaker drawn on it. `level` is the volume you hear (0.0 = silent): a
/// silent speaker gets a cross, others get one or two sound waves.
pub fn speaker_button(ui: &mut egui::Ui, level: f32, tooltip: &str) -> egui::Response {
    let response = ui.add(egui::Button::new("").min_size(egui::vec2(28.0, 22.0)));
    let c = response.rect.center();
    let color = ui.style().interact(&response).fg_stroke.color;
    let stroke = egui::Stroke::new(1.5, color);
    let painter = ui.painter();
    let p = |dx: f32, dy: f32| egui::pos2(c.x + dx, c.y + dy);

    // The speaker: a small box with a cone in front of it.
    painter.rect_filled(
        egui::Rect::from_min_max(p(-8.0, -2.5), p(-4.0, 2.5)),
        0.0,
        color,
    );
    painter.add(egui::Shape::convex_polygon(
        vec![p(-4.5, -2.5), p(0.0, -6.0), p(0.0, 6.0), p(-4.5, 2.5)],
        color,
        egui::Stroke::NONE,
    ));

    if level <= 0.0 {
        painter.line_segment([p(3.0, -3.0), p(8.0, 3.0)], stroke);
        painter.line_segment([p(3.0, 3.0), p(8.0, -3.0)], stroke);
    } else {
        let waves = if level > 0.5 { 2 } else { 1 };
        for wave in 1..=waves {
            let radius = 3.5 * wave as f32 + 1.0;
            let points: Vec<egui::Pos2> = (0..=8)
                .map(|i| {
                    let angle = -0.9 + 1.8 * i as f32 / 8.0;
                    p(1.5 + radius * angle.cos(), radius * angle.sin())
                })
                .collect();
            painter.add(egui::Shape::line(points, stroke));
        }
    }
    response.on_hover_text(tooltip)
}

/// Which symbol a playback button shows.
#[cfg_attr(not(feature = "video"), allow(dead_code))]
#[derive(Clone, Copy, PartialEq)]
pub enum PlayIcon {
    Play,
    Pause,
    Replay,
}

/// A play / pause / replay button with the symbol drawn from shapes, so it needs no font or emoji.
#[cfg_attr(not(feature = "video"), allow(dead_code))]
pub fn play_button(ui: &mut egui::Ui, icon: PlayIcon, tooltip: &str) -> egui::Response {
    let response = ui.add(egui::Button::new("").min_size(egui::vec2(32.0, 22.0)));
    let c = response.rect.center();
    let color = ui.style().interact(&response).fg_stroke.color;
    let painter = ui.painter();

    match icon {
        PlayIcon::Play => {
            painter.add(egui::Shape::convex_polygon(
                vec![
                    egui::pos2(c.x - 3.5, c.y - 5.5),
                    egui::pos2(c.x - 3.5, c.y + 5.5),
                    egui::pos2(c.x + 5.5, c.y),
                ],
                color,
                egui::Stroke::NONE,
            ));
        }
        PlayIcon::Pause => {
            for left in [c.x - 4.5, c.x + 1.5] {
                painter.rect_filled(
                    egui::Rect::from_min_max(
                        egui::pos2(left, c.y - 5.5),
                        egui::pos2(left + 3.0, c.y + 5.5),
                    ),
                    0.0,
                    color,
                );
            }
        }
        PlayIcon::Replay => {
            // An almost-complete circle with an arrowhead where it ends, near the top.
            let radius = 5.5;
            let (start, end_angle) = (-0.7_f32, 4.36_f32); // radians
            let points: Vec<egui::Pos2> = (0..=16)
                .map(|i| {
                    let a = start + (end_angle - start) * i as f32 / 16.0;
                    c + radius * egui::Vec2::angled(a)
                })
                .collect();
            painter.add(egui::Shape::line(points, egui::Stroke::new(1.6, color)));

            let tip_base = c + radius * egui::Vec2::angled(end_angle);
            let along = egui::vec2(-end_angle.sin(), end_angle.cos()); // direction of travel
            let across = egui::vec2(-along.y, along.x);
            painter.add(egui::Shape::convex_polygon(
                vec![
                    tip_base + along * 3.5,
                    tip_base - along * 1.0 + across * 3.0,
                    tip_base - along * 1.0 - across * 3.0,
                ],
                color,
                egui::Stroke::NONE,
            ));
        }
    }
    response.on_hover_text(tooltip)
}

/// A toggle button for looping: two arrows chasing each other, highlighted while it is on.
#[cfg(feature = "video")]
pub fn loop_button(ui: &mut egui::Ui, on: bool, tooltip: &str) -> egui::Response {
    let response = ui.add(
        egui::Button::new("")
            .selected(on)
            .min_size(egui::vec2(28.0, 22.0)),
    );
    let c = response.rect.center();
    let color = if on {
        ui.style()
            .interact_selectable(&response, true)
            .fg_stroke
            .color
    } else {
        ui.visuals().weak_text_color()
    };
    let stroke = egui::Stroke::new(1.5, color);
    let painter = ui.painter();

    // The top arrow (pointing right), then the bottom one (the same, turned half way round).
    for dir in [1.0_f32, -1.0] {
        let p = |dx: f32, dy: f32| c + egui::vec2(dx, dy) * dir;
        painter.add(egui::Shape::line(
            vec![p(-6.5, 1.0), p(-6.5, -4.0), p(3.0, -4.0)],
            stroke,
        ));
        painter.add(egui::Shape::convex_polygon(
            vec![p(2.5, -7.0), p(6.5, -4.0), p(2.5, -1.0)],
            color,
            egui::Stroke::NONE,
        ));
    }
    response.on_hover_text(tooltip)
}

/// The area where the pointer keeps the volume panel open: the speaker, and (while the panel is
/// showing) the panel and everything between them, plus `margin` all round.
#[cfg_attr(not(feature = "video"), allow(dead_code))]
pub fn hover_zone(icon: egui::Rect, panel: Option<egui::Rect>, margin: f32) -> egui::Rect {
    match panel {
        Some(panel) => icon.union(panel),
        None => icon,
    }
    .expand(margin)
}
