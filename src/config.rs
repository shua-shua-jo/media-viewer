//! All tunable settings in one place. Change a value here and rebuild.

use eframe::egui;

/// Name of the subfolder created inside the browsed folder for favorites.
pub const FAV_DIR: &str = "Favorites";

pub const IMAGE_EXTS: &[&str] = &["jpg", "jpeg", "png", "gif", "webp", "bmp"];
pub const VIDEO_EXTS: &[&str] = &["mp4", "mov", "mkv", "avi", "webm", "m4v"];

/// Images larger than this (in either dimension) are downscaled before upload to the GPU.
pub const MAX_TEXTURE_SIDE: u32 = 4096;

/// How many images after / before the current one are decoded in the background.
/// Each preloaded image costs roughly width * height * 4 bytes of memory (e.g. ~48 MB for 12 MP),
/// so lower these if memory matters more than speed.
pub const PRELOAD_AHEAD: usize = 2;
pub const PRELOAD_BEHIND: usize = 1;

/// Number of background decoder threads.
pub const WORKERS: usize = 2;

/// Zoom is relative to "fit to window" (1.0 = whole image visible).
pub const MIN_ZOOM: f32 = 0.2;
pub const MAX_ZOOM: f32 = 8.0;
/// Multiplier used by the zoom buttons and the +/- keys.
pub const ZOOM_STEP: f32 = 1.25;
/// How strongly the mouse wheel zooms (higher = faster).
pub const SCROLL_ZOOM_SPEED: f32 = 0.002;

/// Light red used for a favorited heart.
pub const HEART_RED: egui::Color32 = egui::Color32::from_rgb(255, 120, 140);

/// Smallest size the window can be shrunk to (in points). The toolbar wraps below this width
/// anyway, but anything narrower makes the controls hard to use.
pub const MIN_WINDOW_WIDTH: f32 = 600.0;
pub const MIN_WINDOW_HEIGHT: f32 = 400.0;
/// Videos wider than this are scaled down while decoding (saves CPU and memory).
#[allow(dead_code)]
pub const VIDEO_MAX_WIDTH: u32 = 1920;
/// Start playing as soon as a video is opened.
#[allow(dead_code)]
pub const VIDEO_AUTOPLAY: bool = true;
/// How many decoded frames may wait in memory (each about 8 MB at 1080p).
#[allow(dead_code)]
pub const VIDEO_QUEUE_LEN: usize = 3;
/// Choices in the slideshow interval menu (seconds), and the starting value.
pub const SLIDESHOW_CHOICES: [u32; 5] = [2, 3, 5, 10, 30];
pub const SLIDESHOW_DEFAULT_SECS: u32 = 3;
/// How many deleted files can be undone.
pub const UNDO_LIMIT: usize = 5;
/// Subfolder scanning limits: how deep to go, and the most files to list.
pub const MAX_SCAN_DEPTH: usize = 12;
pub const MAX_SCAN_FILES: usize = 100_000;
/// How often the status bar's "Scanning… N files" count refreshes while a scan runs (milliseconds).
pub const SCAN_STATUS_REFRESH_MS: u64 = 100;
/// How many gif frames may wait in memory (each about 8 MB at 1080p). The first frame is always shown, so this is just for the next few frames.
pub const GIF_QUEUE_LEN: usize = 3;
/// Most background threads for thumbnails. Fewer are used on computers with few cores.
pub const THUMB_MAX_WORKERS: usize = 6;
pub const THUMB_MAX_SIDE: u32 = 256; // Maximum width or height of a thumbnail (pixels).
pub const THUMB_CACHE_MAX: usize = 300; // Maximum number of thumbnails to keep in memory (least recently used go first).
pub const THUMB_UPLOADS_PER_FRAME: usize = 12; // How many thumbnails to upload to the GPU per frame (more = faster scrolling, but more stutter).
/// Sharper thumbnails: after scrolling pauses, visible thumbnails that were shrunk are decoded again
/// at a larger size (up to this many pixels), and at most this many sharp ones are kept in memory.
pub const THUMB_SHARP_MAX_SIDE: u32 = 640;
pub const THUMB_SHARP_CACHE_MAX: usize = 24;
/// How long scrolling (or resizing) must rest before sharper thumbnails are loaded, in seconds.
pub const THUMB_SHARP_DELAY_SECS: f64 = 0.35;
/// Width of the docked thumbnail panel (points). It never changes, so the photo area doesn't jump
/// when you pick another thumbnail size.
pub const THUMB_PANEL_WIDTH: f32 = 272.0;
/// The landscape loader: seconds per sun sweep and per mountain bob, and the pause between
/// frames while it animates (33 ms is about 30 fps; use 16 for 60 fps).
pub const LOADER_SUN_SECS: f64 = 2.0;
pub const LOADER_MOUNTAIN_SECS: f64 = 1.1;
pub const LOADER_FRAME_MS: u64 = 33;
/// The busy indicator: how many dots orbit the ring, and how long one turn takes (seconds).
pub const BUSY_DOTS: usize = 8;
pub const BUSY_SECS_PER_TURN: f64 = 1.0;
/// Sound: how many decoded pieces (about 20 ms each) may wait for the sound card, how far the
/// picture may drift from the sound before it is pulled back (seconds), and the starting volume.
#[allow(dead_code)]
pub const AUDIO_QUEUE_CHUNKS: usize = 32;
#[allow(dead_code)]
pub const AUDIO_RESYNC_SECS: f64 = 0.05;
#[allow(dead_code)]
pub const AUDIO_DEFAULT_VOLUME: f32 = 1.0;
/// Length of the floating volume slider (points).
#[allow(dead_code)]
pub const VIDEO_VOLUME_SLIDER_LENGTH: f32 = 90.0;
/// Shifts the picture against the sound, in seconds. Positive shows the picture later. Use it if
/// your headphones hide some of their delay (Bluetooth often does), so the picture runs ahead of
/// the sound: try 0.15, then adjust by ear.
#[allow(dead_code)]
pub const AUDIO_SYNC_OFFSET_SECS: f64 = 0.0;
/// How long a video waits for the sound card to start (seconds) before it plays without sound.
#[allow(dead_code)]
pub const AUDIO_START_WAIT_SECS: f64 = 2.0;
/// How far (points) around the speaker and the volume panel the pointer can wander before the
/// panel closes.
#[allow(dead_code)]
pub const VIDEO_VOLUME_HOVER_MARGIN: f32 = 10.0;
/// Video thumbnails: how far into the video the picture is taken (0.1 = 10%), and the most
/// packets to read while looking for it.
#[allow(dead_code)]
pub const VIDEO_THUMB_SEEK_FRACTION: f64 = 0.1;
#[allow(dead_code)]
pub const VIDEO_THUMB_MAX_PACKETS: usize = 600;
/// Shift + Left/Right jumps this far in a video (seconds); Shift + Up/Down changes the volume this much.
pub const VIDEO_SEEK_STEP_SECS: f64 = 5.0;
pub const VIDEO_VOLUME_STEP: f32 = 0.1;
