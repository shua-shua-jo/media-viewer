//! Slideshow: automatically moves to the next photo every few seconds. Videos are skipped.

use std::time::{Duration, Instant};

use eframe::egui;

use super::App;
use crate::media::Kind;

pub(super) struct Slideshow {
    pub running: bool,
    /// Seconds each photo stays on screen.
    pub secs: u32,
    /// When the next photo is due.
    next: Instant,
    /// The photo the slideshow last showed; a different index means the user moved themselves.
    seen_index: usize,
}

impl Slideshow {
    pub fn new(secs: u32) -> Self {
        Slideshow {
            running: false,
            secs,
            next: Instant::now(),
            seen_index: 0,
        }
    }

    /// Gives the photo on screen a full interval.
    pub fn restart_timer(&mut self) {
        self.next = Instant::now() + Duration::from_secs(u64::from(self.secs));
    }
}

impl App {
    pub(super) fn toggle_slideshow(&mut self) {
        if self.slideshow.running {
            self.slideshow.running = false;
            self.status = "Slideshow stopped.".into();
            return;
        }
        if !self.items.iter().any(|m| m.kind == Kind::Image) {
            self.status = "Nothing to show: the slideshow only plays photos.".into();
            return;
        }

        self.slideshow.running = true;
        // Starting on a video? Go straight to the next photo.
        if self.items.get(self.index).map(|m| m.kind) != Some(Kind::Image) {
            self.advance_slideshow();
        }
        self.slideshow.seen_index = self.index;
        self.slideshow.restart_timer();
        self.status = format!("Slideshow started (every {} s).", self.slideshow.secs);
    }

    /// Moves to the next photo, skipping videos and wrapping around at the end.
    /// Stops the slideshow if there is no photo to move to.
    pub(super) fn advance_slideshow(&mut self) {
        let n = self.items.len();
        for step in 1..=n {
            let i = (self.index + step) % n;
            if self.items[i].kind == Kind::Image {
                self.index = i;
                return;
            }
        }
        self.slideshow.running = false;
    }

    /// Called every frame while the app is running.
    pub(super) fn tick_slideshow(&mut self, ctx: &egui::Context) {
        if !self.slideshow.running {
            return;
        }
        if self.items.is_empty() {
            self.slideshow.running = false;
            return;
        }

        // If the user moved to another photo themselves, give that photo a full interval.
        if self.index != self.slideshow.seen_index {
            self.slideshow.seen_index = self.index;
            self.slideshow.restart_timer();
        }

        if Instant::now() >= self.slideshow.next {
            self.advance_slideshow();
            self.slideshow.seen_index = self.index;
            self.slideshow.restart_timer();
        }

        // Wake up again when the next photo is due, even if nothing else happens.
        let wait = self
            .slideshow
            .next
            .saturating_duration_since(Instant::now())
            .max(Duration::from_millis(50));
        ctx.request_repaint_after(wait);
    }
}
