//! Background loading: decides which images to keep in memory, uploads finished
//! decodes as textures, and reports the state of the current image.

use std::collections::{HashMap, HashSet};

use eframe::egui;

use super::App;
use crate::config::{PRELOAD_AHEAD, PRELOAD_BEHIND, WORKERS};
use crate::loader::{Key, Loader, decode_image};
use crate::media::{Kind, Media};

/// The decoder threads and the photos they have loaded.
pub(super) struct Images {
    /// Background decoder threads.
    loader: Loader,
    /// Ready-to-draw textures for the current image and its neighbors.
    cache: HashMap<Key, egui::TextureHandle>,
    /// Images that could not be decoded (so we don't retry every frame).
    failed: HashSet<Key>,
    /// The set of images we last asked the loader for, in priority order.
    last_wanted: Vec<Key>,
    /// The last texture that was on screen; kept visible while the next one loads.
    pub shown: Option<egui::TextureHandle>,
}

impl Images {
    pub fn new(ctx: egui::Context) -> Self {
        Images {
            loader: Loader::new(ctx, WORKERS, decode_image),
            cache: HashMap::new(),
            failed: HashSet::new(),
            last_wanted: Vec::new(),
            shown: None,
        }
    }

    /// Forgets everything loaded, for when a new list of files replaces the old one.
    pub fn clear(&mut self) {
        self.cache.clear();
        self.failed.clear();
        self.last_wanted.clear();
        self.shown = None;
    }
}

/// What the UI needs to know about the current image this frame.
pub(super) struct ImageState {
    /// The current image's texture, if it has finished loading.
    pub tex: Option<egui::TextureHandle>,
    /// True if decoding the current image failed.
    pub failed: bool,
    /// True while the current image is still being decoded.
    pub loading: bool,
}

impl App {
    /// Per-frame entry point: collect finished decodes, re-plan the preload window,
    /// and report the state of the current image.
    pub(super) fn sync_images(
        &mut self,
        ctx: &egui::Context,
        current: &Option<Media>,
    ) -> ImageState {
        let current_key: Option<Key> = current
            .as_ref()
            .filter(|m| m.kind == Kind::Image)
            .map(|m| self.key_for(m));

        self.pump_loader(ctx, current_key.as_ref());
        self.update_wanted();

        let tex = current_key
            .as_ref()
            .and_then(|k| self.images.cache.get(k).cloned());
        let failed = current_key
            .as_ref()
            .map(|k| self.images.failed.contains(k))
            .unwrap_or(false);

        match (&tex, current) {
            (Some(t), _) => self.images.shown = Some(t.clone()),
            (None, None) => self.images.shown = None,
            (None, Some(m)) if m.kind == Kind::Video => self.images.shown = None,
            _ => {} // keep showing the previous image while this one loads
        }

        let loading = current_key.is_some() && tex.is_none() && !failed;
        ImageState {
            tex,
            failed,
            loading,
        }
    }

    /// The cache key for a file: its path plus its current view-only rotation.
    pub(super) fn key_for(&self, media: &Media) -> Key {
        (
            media.path.clone(),
            self.rotations.get(&media.path).copied().unwrap_or(0),
        )
    }

    /// Collects finished decodes from the background threads and uploads them as textures.
    /// At most one upload per frame, so several large images arriving together can't cause a hitch.
    fn pump_loader(&mut self, ctx: &egui::Context, current_key: Option<&Key>) {
        while let Some(loaded) = self.images.loader.try_recv() {
            if !self.images.last_wanted.contains(&loaded.key) {
                continue; // we've moved on; drop it
            }
            match loaded.result {
                Ok(color) => {
                    let name = loaded.key.0.to_string_lossy().to_string();
                    let tex = ctx.load_texture(name, color, Default::default());
                    self.images.cache.insert(loaded.key, tex);
                    ctx.request_repaint(); // handle any remaining results next frame
                    break;
                }
                Err(e) => {
                    if Some(&loaded.key) == current_key {
                        self.status = format!("Could not load image: {e}");
                    }
                    self.images.failed.insert(loaded.key);
                }
            }
        }
    }

    /// Works out which images should be in memory (current + a few neighbors), frees the rest,
    /// and tells the loader what to decode next. Does nothing if the set hasn't changed.
    fn update_wanted(&mut self) {
        let n = if self.photo_hidden() {
            0
        } else {
            self.items.len() as isize
        };
        let mut offsets: Vec<isize> = vec![0];
        for k in 1..=PRELOAD_AHEAD.max(PRELOAD_BEHIND) {
            if k <= PRELOAD_AHEAD {
                offsets.push(k as isize);
            }
            if k <= PRELOAD_BEHIND {
                offsets.push(-(k as isize));
            }
        }

        let mut wanted: Vec<Key> = Vec::new();
        if n > 0 {
            for off in offsets {
                let i = (self.index as isize + off).rem_euclid(n) as usize;
                let m = &self.items[i];
                if m.kind != Kind::Image {
                    continue;
                }
                let key = self.key_for(m);
                if !wanted.contains(&key) {
                    wanted.push(key);
                }
            }
        }

        if wanted == self.images.last_wanted {
            return;
        }

        // Free anything outside the window, then queue what's missing.
        self.images.cache.retain(|k, _| wanted.contains(k));
        self.images.failed.retain(|k| wanted.contains(k));
        let cache = &self.images.cache;
        let failed = &self.images.failed;
        self.images
            .loader
            .set_wanted(&wanted, |k| cache.contains_key(k) || failed.contains(k));
        self.images.last_wanted = wanted;
    }
}
