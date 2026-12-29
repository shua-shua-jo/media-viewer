//! Stand-in used when the app is built without the `video` feature.

use std::path::Path;

use eframe::egui;

/// Can never be constructed, so none of its methods can ever be called.
pub enum Player {}

impl Player {
    pub fn open(_path: &Path, _ctx: &egui::Context) -> Result<Player, String> {
        Err("this build has no embedded video playback".to_string())
    }

    pub fn path(&self) -> &Path {
        match *self {}
    }

    pub fn show(&mut self, _ui: &mut egui::Ui) {
        match *self {}
    }

    pub fn toggle_pause(&mut self) {
        match *self {}
    }

    pub fn set_extra_turns(&mut self, _turns: u8) {
        match *self {}
    }

    pub fn seek_by(&mut self, _secs: f64) {
        match *self {}
    }

    pub fn change_volume(&mut self, _delta: f32) {
        match *self {}
    }

    pub fn toggle_loop(&mut self) {
        match *self {}
    }
}

/// The `--video-check` result for a build with no embedded video.
pub fn self_check() -> i32 {
    2
}

/// Videos get no picture in a build without embedded video.
pub fn thumbnail(_path: &Path, _side: u32) -> Result<image::DynamicImage, String> {
    Err("this build cannot read videos".to_string())
}
