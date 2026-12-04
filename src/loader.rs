//! Background image decoding, so the UI never waits on the disk or the decoder.

use std::collections::{HashSet, VecDeque};
use std::panic::{AssertUnwindSafe, catch_unwind};
use std::path::{Path, PathBuf};
use std::sync::mpsc::{self, Receiver};
use std::sync::{Arc, Condvar, Mutex};
use std::thread;

use eframe::egui;
use image::metadata::Orientation;
use image::{DynamicImage, ImageDecoder, ImageReader};

use crate::config::MAX_TEXTURE_SIDE;

/// Identifies one decoded image: the file plus its view-only rotation (quarter turns).
pub type Key = (PathBuf, u8);

/// Decodes a photo and applies the camera's EXIF orientation so portrait photos stand upright.
/// (The image crate reads the orientation tag for JPEG and WebP; other formats are left as they are.)
pub fn decode_oriented(path: &Path) -> Result<DynamicImage, String> {
    let mut decoder = ImageReader::open(path)
        .map_err(|e| e.to_string())?
        .with_guessed_format()
        .map_err(|e| e.to_string())?
        .into_decoder()
        .map_err(|e| e.to_string())?;
    let orientation = decoder.orientation().unwrap_or(Orientation::NoTransforms);
    let mut img = DynamicImage::from_decoder(decoder).map_err(|e| e.to_string())?;
    img.apply_orientation(orientation);
    Ok(img)
}

/// Decodes a photo for the main view: orientation applied, scaled down if huge, view rotation applied.
/// Runs on a background thread; the file on disk is never modified.
pub fn decode_image(path: &Path, quarter_turns: u8) -> Result<egui::ColorImage, String> {
    let mut img = decode_oriented(path)?;
    if img.width() > MAX_TEXTURE_SIDE || img.height() > MAX_TEXTURE_SIDE {
        img = img.thumbnail(MAX_TEXTURE_SIDE, MAX_TEXTURE_SIDE);
    }
    img = match quarter_turns % 4 {
        1 => img.rotate90(),
        2 => img.rotate180(),
        3 => img.rotate270(),
        _ => img,
    };
    let rgba = img.to_rgba8();
    let size = [rgba.width() as usize, rgba.height() as usize];
    Ok(egui::ColorImage::from_rgba_unmultiplied(
        size,
        rgba.as_raw(),
    ))
}

struct Shared {
    /// Images waiting to be decoded, most important first.
    queue: Mutex<VecDeque<Key>>,
    /// Images a worker is decoding right now.
    inflight: Mutex<HashSet<Key>>,
    wake: Condvar,
}

/// A finished (or failed) decode, sent back to the UI thread.
pub struct Loaded {
    pub key: Key,
    pub result: Result<egui::ColorImage, String>,
}

/// What a worker runs for each job: decode `path` (with a view rotation in quarter turns).
pub type DecodeFn = fn(&Path, u8) -> Result<egui::ColorImage, String>;

/// A small pool of background threads that decode images.
pub struct Loader {
    shared: Arc<Shared>,
    rx: Receiver<Loaded>,
}

impl Loader {
    pub fn new(ctx: egui::Context, workers: usize, decode: DecodeFn) -> Self {
        let shared = Arc::new(Shared {
            queue: Mutex::new(VecDeque::new()),
            inflight: Mutex::new(HashSet::new()),
            wake: Condvar::new(),
        });
        let (tx, rx) = mpsc::channel::<Loaded>();

        for _ in 0..workers {
            let shared = Arc::clone(&shared);
            let tx = tx.clone();
            let ctx = ctx.clone();
            thread::spawn(move || {
                loop {
                    // Wait for a job; mark it in flight while still holding the queue lock.
                    let key = {
                        let mut queue = shared.queue.lock().unwrap();
                        loop {
                            if let Some(k) = queue.pop_front() {
                                shared.inflight.lock().unwrap().insert(k.clone());
                                break k;
                            }
                            queue = shared.wake.wait(queue).unwrap();
                        }
                    };

                    let result = catch_unwind(AssertUnwindSafe(|| decode(&key.0, key.1)))
                        .unwrap_or_else(|_| Err("decoder crashed on this file".to_string()));

                    let _ = tx.send(Loaded {
                        key: key.clone(),
                        result,
                    });
                    shared.inflight.lock().unwrap().remove(&key);
                    ctx.request_repaint(); // wake the UI so it picks up the result
                }
            });
        }

        Loader { shared, rx }
    }

    /// Replaces the waiting jobs with `wanted` (in priority order), skipping anything
    /// already finished (`skip`) or currently being decoded.
    pub fn set_wanted(&self, wanted: &[Key], skip: impl Fn(&Key) -> bool) {
        {
            let mut queue = self.shared.queue.lock().unwrap();
            let inflight = self.shared.inflight.lock().unwrap();
            queue.clear();
            for k in wanted {
                if !skip(k) && !inflight.contains(k) {
                    queue.push_back(k.clone());
                }
            }
        }
        self.shared.wake.notify_all();
    }

    /// Returns the next finished decode, if any, without waiting.
    pub fn try_recv(&self) -> Option<Loaded> {
        self.rx.try_recv().ok()
    }
}
