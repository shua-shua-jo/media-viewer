//! Thumbnails for the side panel and the grid.
//!
//! Kept light on purpose:
//!   - only the thumbnails that are on screen (plus one row either side) are ever decoded,
//!   - they are decoded small (at most `THUMB_MAX_SIDE` pixels) on a couple of background threads,
//!   - at most `THUMB_CACHE_MAX` stay in memory (least recently used go first),
//!   - only a few are uploaded to the GPU per frame, so scrolling never stutters,
//!   - nothing is written to disk.

use std::collections::{HashMap, HashSet};
use std::path::{Path, PathBuf};

use eframe::egui;

use crate::config::{THUMB_CACHE_MAX, THUMB_MAX_SIDE, THUMB_UPLOADS_PER_FRAME, THUMB_WORKERS};
use crate::loader::{Key, Loader, decode_oriented};

/// Decodes a small, correctly oriented version of a photo. (The rotation argument is unused:
/// thumbnails always show the photo as it is on disk.)
pub fn decode_thumbnail(path: &Path, _rotation: u8) -> Result<egui::ColorImage, String> {
    let mut img = decode_oriented(path)?;
    if img.width() > THUMB_MAX_SIDE || img.height() > THUMB_MAX_SIDE {
        img = img.thumbnail(THUMB_MAX_SIDE, THUMB_MAX_SIDE);
    }
    let rgba = img.to_rgba8();
    let size = [rgba.width() as usize, rgba.height() as usize];
    Ok(egui::ColorImage::from_rgba_unmultiplied(
        size,
        rgba.as_raw(),
    ))
}

struct Entry {
    texture: egui::TextureHandle,
    last_used: u64,
}

pub struct ThumbCache {
    loader: Loader,
    entries: HashMap<PathBuf, Entry>,
    /// Files that could not be decoded, so we don't retry them every frame.
    failed: HashSet<PathBuf>,
    /// What we last asked the loader for (in priority order).
    wanted: Vec<Key>,
    /// Ticks up on every use; the entry with the smallest value is the least recently used.
    clock: u64,
}

impl ThumbCache {
    pub fn new(ctx: egui::Context) -> Self {
        ThumbCache {
            loader: Loader::new(ctx, THUMB_WORKERS, decode_thumbnail),
            entries: HashMap::new(),
            failed: HashSet::new(),
            wanted: Vec::new(),
            clock: 0,
        }
    }

    /// Call once per frame with the files that are visible (most important first). Starts decoding
    /// whatever is missing, drops work for things that scrolled away, and picks up finished thumbnails.
    pub fn request(&mut self, ctx: &egui::Context, visible: &[PathBuf]) {
        let wanted: Vec<Key> = visible.iter().map(|p| (p.clone(), 0)).collect();
        if wanted != self.wanted {
            let entries = &self.entries;
            let failed = &self.failed;
            self.loader.set_wanted(&wanted, |k| {
                entries.contains_key(&k.0) || failed.contains(&k.0)
            });
            self.wanted = wanted;
        }
        self.pump(ctx);
    }

    /// The thumbnail for `path`, if it has been decoded (and marks it as recently used).
    pub fn get(&mut self, path: &Path) -> Option<&egui::TextureHandle> {
        self.clock += 1;
        let now = self.clock;
        self.entries.get_mut(path).map(|entry| {
            entry.last_used = now;
            &entry.texture
        })
    }

    fn pump(&mut self, ctx: &egui::Context) {
        let mut uploaded = 0;
        while let Some(done) = self.loader.try_recv() {
            if !self.wanted.contains(&done.key) {
                continue; // scrolled away while it was being decoded
            }
            match done.result {
                Ok(image) => {
                    self.insert(ctx, done.key.0, image);
                    uploaded += 1;
                    if uploaded >= THUMB_UPLOADS_PER_FRAME {
                        ctx.request_repaint(); // the rest next frame
                        break;
                    }
                }
                Err(_) => {
                    self.failed.insert(done.key.0);
                }
            }
        }
    }

    fn insert(&mut self, ctx: &egui::Context, path: PathBuf, image: egui::ColorImage) {
        self.clock += 1;
        let texture = ctx.load_texture(path.to_string_lossy(), image, egui::TextureOptions::LINEAR);
        self.entries.insert(
            path,
            Entry {
                texture,
                last_used: self.clock,
            },
        );

        while self.entries.len() > THUMB_CACHE_MAX {
            let oldest = self
                .entries
                .iter()
                .min_by_key(|(_, e)| e.last_used)
                .map(|(k, _)| k.clone());
            match oldest {
                Some(k) => {
                    self.entries.remove(&k);
                }
                None => break,
            }
        }
    }

    #[cfg(test)]
    fn len(&self) -> usize {
        self.entries.len()
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::time::{SystemTime, UNIX_EPOCH};

    fn temp_dir(tag: &str) -> PathBuf {
        let nanos = SystemTime::now()
            .duration_since(UNIX_EPOCH)
            .unwrap()
            .as_nanos();
        let dir = std::env::temp_dir().join(format!(
            "media_viewer_thumb_test_{tag}_{}_{nanos}",
            std::process::id()
        ));
        std::fs::create_dir_all(&dir).unwrap();
        dir
    }

    fn tiny_image() -> egui::ColorImage {
        egui::ColorImage::from_rgba_unmultiplied([2, 2], &[255; 16])
    }

    #[test]
    fn large_photos_are_shrunk_keeping_their_proportions() {
        let dir = temp_dir("shrink");
        let path = dir.join("wide.png");
        image::RgbImage::new(1000, 500).save(&path).unwrap();

        let thumb = decode_thumbnail(&path, 0).unwrap();

        assert_eq!(
            thumb.size,
            [THUMB_MAX_SIDE as usize, (THUMB_MAX_SIDE / 2) as usize]
        );
        std::fs::remove_dir_all(&dir).unwrap();
    }

    #[test]
    fn small_photos_are_not_enlarged() {
        let dir = temp_dir("small");
        let path = dir.join("small.png");
        image::RgbImage::new(100, 50).save(&path).unwrap();

        let thumb = decode_thumbnail(&path, 0).unwrap();

        assert_eq!(thumb.size, [100, 50]);
        std::fs::remove_dir_all(&dir).unwrap();
    }

    #[test]
    fn an_unreadable_file_is_an_error_not_a_crash() {
        assert!(decode_thumbnail(Path::new("/no/such/photo.jpg"), 0).is_err());
    }

    #[test]
    fn the_cache_never_holds_more_than_its_limit_and_drops_the_least_recently_used() {
        let ctx = egui::Context::default();
        let mut cache = ThumbCache::new(ctx.clone());

        for i in 0..THUMB_CACHE_MAX {
            cache.insert(&ctx, PathBuf::from(format!("{i}.jpg")), tiny_image());
        }
        // Use the first one, so it is no longer the oldest.
        assert!(cache.get(Path::new("0.jpg")).is_some());

        cache.insert(&ctx, PathBuf::from("new.jpg"), tiny_image());

        assert_eq!(cache.len(), THUMB_CACHE_MAX);
        assert!(cache.get(Path::new("0.jpg")).is_some()); // kept: recently used
        assert!(cache.get(Path::new("1.jpg")).is_none()); // evicted: least recently used
        assert!(cache.get(Path::new("new.jpg")).is_some());
    }
}
