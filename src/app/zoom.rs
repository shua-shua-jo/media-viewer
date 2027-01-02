//! Zoom and pan of the photo on screen. View-only state: nothing here touches the file.

use std::path::PathBuf;

use eframe::egui;

use crate::config::{MAX_ZOOM, MIN_ZOOM};

pub(super) struct Zoom {
    /// Current zoom (1.0 = fit to window).
    pub level: f32,
    /// Zoom at the end of the previous frame, used to keep the view centered when the slider moves.
    pub prev_level: f32,
    /// Pan offset in screen points.
    pub pan: egui::Vec2,
    /// The file this zoom/pan belongs to.
    path: Option<PathBuf>,
}

impl Zoom {
    pub fn new() -> Self {
        Zoom {
            level: 1.0,
            prev_level: 1.0,
            pan: egui::Vec2::ZERO,
            path: None,
        }
    }

    /// Back to "fit to window".
    pub fn reset(&mut self) {
        self.level = 1.0;
        self.prev_level = 1.0;
        self.pan = egui::Vec2::ZERO;
    }

    pub fn scale_by(&mut self, factor: f32) {
        self.level = (self.level * factor).clamp(MIN_ZOOM, MAX_ZOOM);
    }

    /// Call with the file on screen: each new one starts at "fit to window".
    pub fn follow(&mut self, path: Option<PathBuf>) {
        if path != self.path {
            self.reset();
            self.path = path;
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn scaling_stays_within_the_limits() {
        let mut zoom = Zoom::new();
        zoom.scale_by(1000.0);
        assert_eq!(zoom.level, MAX_ZOOM);
        zoom.scale_by(0.0);
        assert_eq!(zoom.level, MIN_ZOOM);
    }

    #[test]
    fn only_a_different_file_resets_the_zoom() {
        let mut zoom = Zoom::new();
        zoom.follow(Some("a.jpg".into()));
        zoom.scale_by(2.0);

        zoom.follow(Some("a.jpg".into()));
        assert_eq!(zoom.level, 2.0);

        zoom.follow(Some("b.jpg".into()));
        assert_eq!(zoom.level, 1.0);
    }
}
