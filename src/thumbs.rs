//! Thumbnails for the side panel and the grid.
//!
//! Kept light on purpose:
//!   - only the thumbnails that are on screen (plus one row either side) are ever decoded,
//!   - they are first decoded small (at most `THUMB_MAX_SIDE` pixels) on a couple of background threads,
//!   - when scrolling rests, the visible ones that need more detail (large tiles, high-DPI screens)
//!     are decoded again, sharper, and only those few are kept,
//!   - both kinds live in small least-recently-used caches,
//!   - only a few are uploaded to the GPU per frame, so scrolling never stutters,
//!   - nothing is written to disk.

use std::collections::{HashMap, HashSet};
use std::path::{Path, PathBuf};

use eframe::egui;

use crate::config::{
    THUMB_CACHE_MAX, THUMB_MAX_SIDE, THUMB_MAX_WORKERS, THUMB_SHARP_CACHE_MAX,
    THUMB_SHARP_MAX_SIDE, THUMB_UPLOADS_PER_FRAME, VIDEO_EXTS,
};
use crate::loader::{Key, Loader, decode_oriented};

/// Sharper thumbnails come in sizes that are multiples of this many pixels ("size classes").
const TIER_PX: u32 = 64;

/// Stands for "the preview built into the file" where a size class is expected.
const PREVIEW: u8 = u8::MAX;

fn is_jpeg(path: &Path) -> bool {
    path.extension()
        .and_then(|e| e.to_str())
        .is_some_and(|e| e.eq_ignore_ascii_case("jpg") || e.eq_ignore_ascii_case("jpeg"))
}

/// Which sharper size class tiles `tile_px` pixels wide need (0 = the normal small thumbnail is enough).
pub fn sharp_tier(tile_px: f32) -> u8 {
    // 1.2: tall photos are cropped to fill a wide tile, so their long side must be a bit larger.
    let need = (tile_px * 1.2).ceil() as u32;
    if need <= THUMB_MAX_SIDE {
        0
    } else {
        need.div_ceil(TIER_PX).min(THUMB_SHARP_MAX_SIDE / TIER_PX) as u8
    }
}

fn is_video(path: &Path) -> bool {
    path.extension()
        .and_then(|e| e.to_str())
        .is_some_and(|e| VIDEO_EXTS.iter().any(|v| v.eq_ignore_ascii_case(e)))
}

/// Decodes a correctly oriented thumbnail. `tier` 0 is the normal small size; higher values are the
/// sharper size classes (`tier * 64` pixels). Photos smaller than the size are left as they are.
pub fn decode_thumbnail(path: &Path, tier: u8) -> Result<egui::ColorImage, String> {
    if tier == PREVIEW {
        return crate::preview::decode_preview(path);
    }
    let side = if tier == 0 {
        THUMB_MAX_SIDE
    } else {
        (tier as u32 * TIER_PX).min(THUMB_SHARP_MAX_SIDE)
    };
    let mut img = if is_video(path) {
        crate::video::thumbnail(path, side)?
    } else {
        decode_oriented(path)?
    };
    if img.width() > side || img.height() > side {
        img = img.thumbnail(side, side);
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

struct Sharp {
    texture: egui::TextureHandle,
    last_used: u64,
    tier: u8,
}

/// One thread per core, leaving one for the window, and never fewer than 2.
fn worker_count() -> usize {
    let cores = std::thread::available_parallelism().map_or(2, |n| n.get());
    cores.saturating_sub(1).clamp(2, THUMB_MAX_WORKERS)
}

pub struct ThumbCache {
    loader: Loader,
    /// The normal small thumbnails.
    entries: HashMap<PathBuf, Entry>,
    /// Sharper replacements for the few thumbnails that are visible and at rest.
    sharp: HashMap<PathBuf, Sharp>,
    /// Files that could not be decoded, so we don't retry them every frame.
    failed: HashSet<PathBuf>,
    /// What we last asked the loader for (in priority order).
    wanted: Vec<Key>,
    /// Ticks up on every use; the entry with the smallest value is the least recently used.
    clock: u64,
    /// Thumbnails that are still only the built-in preview.
    previews: HashSet<PathBuf>,
    /// Files without a usable built-in preview.
    no_preview: HashSet<PathBuf>,
}

impl ThumbCache {
    pub fn new(ctx: egui::Context) -> Self {
        ThumbCache {
            loader: Loader::new(ctx, worker_count(), decode_thumbnail),
            entries: HashMap::new(),
            sharp: HashMap::new(),
            failed: HashSet::new(),
            wanted: Vec::new(),
            clock: 0,
            previews: HashSet::new(),
            no_preview: HashSet::new(),
        }
    }

    /// Call once per frame. `near` is what is on screen plus a row either side (most important
    /// first). `sharp` is `Some((tier, visible))` only while scrolling is at rest: the visible
    /// thumbnails to upgrade, and their size class. Starts decoding what is missing, drops work for
    /// things that scrolled away, and picks up finished thumbnails.
    pub fn request(
        &mut self,
        ctx: &egui::Context,
        near: &[PathBuf],
        sharp: Option<(u8, &[PathBuf])>,
    ) {
        let mut wanted: Vec<Key> = near
            .iter()
            .filter(|p| is_jpeg(p))
            .map(|p| (p.clone(), PREVIEW))
            .collect();
        wanted.extend(near.iter().map(|p| (p.clone(), 0)));
        if let Some((tier, visible)) = sharp {
            for path in visible.iter().take(THUMB_SHARP_CACHE_MAX) {
                // Only thumbnails that were actually shrunk can get sharper; a small photo already
                // has all of its detail.
                let was_shrunk = !self.previews.contains(path)
                    && self.entries.get(path).is_some_and(|e| {
                        let [w, h] = e.texture.resolution();
                        w.max(h) >= THUMB_MAX_SIDE as usize
                    });
                if was_shrunk {
                    wanted.push((path.clone(), tier));
                }
            }
        }

        if wanted != self.wanted {
            let (entries, sharp, failed) = (&self.entries, &self.sharp, &self.failed);
            let (previews, no_preview) = (&self.previews, &self.no_preview);
            self.loader.set_wanted(&wanted, |(path, tier)| {
                if failed.contains(path) {
                    return true;
                }
                match *tier {
                    PREVIEW => entries.contains_key(path) || no_preview.contains(path),
                    0 => entries.contains_key(path) && !previews.contains(path),
                    t => sharp.get(path).is_some_and(|s| s.tier >= t),
                }
            });
            self.wanted = wanted;
        }
        self.pump(ctx);
    }

    /// The best thumbnail we have for `path` (the sharp one if there is one of at least `tier`),
    /// and marks it as recently used.
    pub fn get(&mut self, path: &Path, tier: u8) -> Option<&egui::TextureHandle> {
        self.clock += 1;
        let now = self.clock;
        if tier > 0
            && let Some(s) = self.sharp.get_mut(path)
            && s.tier >= tier
        {
            s.last_used = now;
            return Some(&s.texture);
        }
        self.entries.get_mut(path).map(|e| {
            e.last_used = now;
            &e.texture
        })
    }

    fn pump(&mut self, ctx: &egui::Context) {
        let mut uploaded = 0;
        while let Some(done) = self.loader.try_recv() {
            if !self.wanted.contains(&done.key) {
                continue; // scrolled away while it was being decoded
            }
            let (path, tier) = done.key;
            match done.result {
                Ok(image) => {
                    if tier == PREVIEW {
                        if self.entries.contains_key(&path) {
                            continue; // the normal thumbnail got there first
                        }
                        self.previews.insert(path.clone());
                        self.insert(ctx, path, image);
                    } else if tier == 0 {
                        self.previews.remove(&path);
                        self.insert(ctx, path, image);
                    } else {
                        self.insert_sharp(ctx, path, tier, image);
                    }
                    uploaded += 1;
                    if uploaded >= THUMB_UPLOADS_PER_FRAME {
                        ctx.request_repaint(); // the rest next frame
                        break;
                    }
                }
                Err(_) if tier == PREVIEW => {
                    self.no_preview.insert(path);
                }
                Err(_) => {
                    self.failed.insert(path);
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

    fn insert_sharp(
        &mut self,
        ctx: &egui::Context,
        path: PathBuf,
        tier: u8,
        image: egui::ColorImage,
    ) {
        self.clock += 1;
        let texture = ctx.load_texture(path.to_string_lossy(), image, egui::TextureOptions::LINEAR);
        self.sharp.insert(
            path,
            Sharp {
                texture,
                last_used: self.clock,
                tier,
            },
        );
        while self.sharp.len() > THUMB_SHARP_CACHE_MAX {
            let oldest = self
                .sharp
                .iter()
                .min_by_key(|(_, s)| s.last_used)
                .map(|(k, _)| k.clone());
            match oldest {
                Some(k) => {
                    self.sharp.remove(&k);
                }
                None => break,
            }
        }
    }

    #[cfg(test)]
    fn len(&self) -> usize {
        self.entries.len()
    }

    #[cfg(test)]
    fn sharp_len(&self) -> usize {
        self.sharp.len()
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

    fn image_of(side: usize) -> egui::ColorImage {
        egui::ColorImage::from_rgba_unmultiplied([side, side], &vec![255; side * side * 4])
    }

    #[test]
    fn large_photos_are_shrunk_keeping_their_proportions() {
        let dir = temp_dir("shrink");
        let path = dir.join("wide.png");
        image::RgbImage::new(1000, 500).save(&path).unwrap();

        let thumb = decode_thumbnail(&path, 0).unwrap();

        assert_eq!(
            thumb.resolution(),
            [THUMB_MAX_SIDE as usize, (THUMB_MAX_SIDE / 2) as usize]
        );
        std::fs::remove_dir_all(&dir).unwrap();
    }

    #[test]
    fn a_sharper_size_class_decodes_larger_but_never_enlarges() {
        let dir = temp_dir("sharp");
        let big = dir.join("big.png");
        let small = dir.join("small.png");
        image::RgbImage::new(2000, 1000).save(&big).unwrap();
        image::RgbImage::new(100, 50).save(&small).unwrap();

        // size class 6 = 384 pixels on the long side
        assert_eq!(decode_thumbnail(&big, 6).unwrap().resolution(), [384, 192]);
        assert_eq!(decode_thumbnail(&small, 6).unwrap().resolution(), [100, 50]);
        std::fs::remove_dir_all(&dir).unwrap();
    }

    #[test]
    fn small_tiles_need_no_sharper_thumbnail_and_large_ones_are_capped() {
        assert_eq!(sharp_tier(100.0), 0); // 120 px needed, the normal thumbnail has 256
        assert_eq!(sharp_tier(300.0), 6); // 360 px needed -> 384
        assert_eq!(sharp_tier(5000.0) as u32 * TIER_PX, THUMB_SHARP_MAX_SIDE);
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
            cache.insert(&ctx, PathBuf::from(format!("{i}.jpg")), image_of(2));
        }
        assert!(cache.get(Path::new("0.jpg"), 0).is_some()); // now recently used

        cache.insert(&ctx, PathBuf::from("new.jpg"), image_of(2));

        assert_eq!(cache.len(), THUMB_CACHE_MAX);
        assert!(cache.get(Path::new("0.jpg"), 0).is_some());
        assert!(cache.get(Path::new("1.jpg"), 0).is_none());
        assert!(cache.get(Path::new("new.jpg"), 0).is_some());
    }

    #[test]
    fn the_sharp_cache_is_capped_separately() {
        let ctx = egui::Context::default();
        let mut cache = ThumbCache::new(ctx.clone());

        for i in 0..(THUMB_SHARP_CACHE_MAX + 5) {
            cache.insert_sharp(&ctx, PathBuf::from(format!("{i}.jpg")), 6, image_of(4));
        }

        assert_eq!(cache.sharp_len(), THUMB_SHARP_CACHE_MAX);
    }

    #[test]
    fn get_prefers_a_sharp_thumbnail_when_it_is_sharp_enough() {
        let ctx = egui::Context::default();
        let mut cache = ThumbCache::new(ctx.clone());
        let path = PathBuf::from("a.jpg");
        cache.insert(&ctx, path.clone(), image_of(2));
        cache.insert_sharp(&ctx, path.clone(), 3, image_of(4));

        assert_eq!(cache.get(&path, 0).unwrap().resolution(), [2, 2]); // no upgrade wanted
        assert_eq!(cache.get(&path, 3).unwrap().resolution(), [4, 4]); // exactly sharp enough
        assert_eq!(cache.get(&path, 2).unwrap().resolution(), [4, 4]); // sharper than needed is fine
        assert_eq!(cache.get(&path, 5).unwrap().resolution(), [2, 2]); // not sharp enough: use the small one
    }

    #[test]
    fn videos_are_recognised_whatever_the_case() {
        assert!(is_video(Path::new("a.mp4")));
        assert!(is_video(Path::new("a.MOV")));
        assert!(!is_video(Path::new("a.jpg")));
        assert!(!is_video(Path::new("mp4")));
    }

    #[test]
    fn a_broken_video_is_an_error_not_a_crash() {
        let dir = temp_dir("badvideo");
        let path = dir.join("broken.mp4");
        std::fs::write(&path, b"not a video").unwrap();

        assert!(decode_thumbnail(&path, 0).is_err());
        std::fs::remove_dir_all(&dir).unwrap();
    }
}
