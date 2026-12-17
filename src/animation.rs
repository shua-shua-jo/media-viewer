//! Animated GIF, WebP and APNG playback.
//!
//! A background thread decodes the GIF frame by frame and sends the frames over a small bounded
//! channel; the UI thread shows each one for its own delay and uploads it to a single texture.
//! When the GIF ends, the thread simply decodes it again from the start, so it loops forever while
//! only a few frames are ever held in memory. A GIF with a single frame is shown once and stops.

use std::fs::File;
use std::io::BufReader;
use std::path::{Path, PathBuf};
use std::sync::Arc;
use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::mpsc::{self, Receiver, SyncSender};
use std::thread;
use std::time::{Duration, Instant};

use eframe::egui;
use image::codecs::gif::GifDecoder;
use image::codecs::png::PngDecoder;
use image::codecs::webp::WebPDecoder;
use image::{AnimationDecoder, DynamicImage, Frame, Frames};

use crate::config::{GIF_QUEUE_LEN, MAX_TEXTURE_SIDE};

/// Whether `path` has a `.gif` extension.
pub fn is_gif(path: &Path) -> bool {
    path.extension()
        .and_then(|e| e.to_str())
        .map(|e| e.eq_ignore_ascii_case("gif"))
        .unwrap_or(false)
}

/// The animated formats we can play.
#[derive(Clone, Copy, PartialEq, Eq, Debug)]
pub enum AnimFormat {
    Gif,
    WebP,
    /// Animated PNG (APNG), which uses the ordinary `.png` extension.
    Png,
}

/// Which animated format `path` could be, judging by its extension. PNG and WebP files are usually
/// still images, so for those the decoder thread checks the file and reports back if it isn't animated.
pub fn animation_format(path: &Path) -> Option<AnimFormat> {
    let ext = path.extension()?.to_str()?.to_ascii_lowercase();
    match ext.as_str() {
        "gif" => Some(AnimFormat::Gif),
        "webp" => Some(AnimFormat::WebP),
        "png" => Some(AnimFormat::Png),
        _ => None,
    }
}

struct AnimFrame {
    image: egui::ColorImage,
    delay: Duration,
}

enum Msg {
    Frame(AnimFrame),
    /// The file is a still image after all (a normal PNG or WebP): nothing to play.
    NotAnimated,
    Error(String),
}

pub struct AnimPlayer {
    path: PathBuf,
    /// View-only rotation (quarter turns) the frames were prepared with.
    rotation: u8,
    rx: Receiver<Msg>,
    stop: Arc<AtomicBool>,
    texture: Option<egui::TextureHandle>,
    /// When the frame on screen should be replaced by the next one.
    shown_until: Instant,
    paused: bool,
    /// Time left on the current frame when paused.
    remaining: Duration,
    /// The decoder has finished and sent everything (a one-frame GIF).
    finished: bool,
    error: Option<String>,
}

impl AnimPlayer {
    pub fn open(path: &Path, rotation: u8, ctx: &egui::Context) -> AnimPlayer {
        let (tx, rx) = mpsc::sync_channel::<Msg>(GIF_QUEUE_LEN);
        let stop = Arc::new(AtomicBool::new(false));

        {
            let path = path.to_path_buf();
            let stop = Arc::clone(&stop);
            let ctx = ctx.clone();
            thread::spawn(move || decode_thread(path, rotation, tx, stop, ctx));
        }

        AnimPlayer {
            path: path.to_path_buf(),
            rotation,
            rx,
            stop,
            texture: None,
            shown_until: Instant::now(),
            paused: false,
            remaining: Duration::ZERO,
            finished: false,
            error: None,
        }
    }

    /// Whether this player is already playing `path` with the given rotation.
    pub fn is_for(&self, path: &Path, rotation: u8) -> bool {
        self.path == path && self.rotation == rotation
    }

    /// The frame currently on screen, once the first one has been decoded.
    pub fn texture(&self) -> Option<&egui::TextureHandle> {
        self.texture.as_ref()
    }

    pub fn toggle_pause(&mut self) {
        if self.paused {
            self.paused = false;
            self.shown_until = Instant::now() + self.remaining;
        } else {
            self.remaining = self.shown_until.saturating_duration_since(Instant::now());
            self.paused = true;
        }
    }

    /// Called every frame: shows the next GIF frame when the current one's time is up.
    pub fn pump(&mut self, ctx: &egui::Context) {
        if self.paused || self.finished || self.error.is_some() {
            return;
        }

        let now = Instant::now();
        if self.texture.is_none() || now >= self.shown_until {
            match self.rx.try_recv() {
                Ok(Msg::Frame(frame)) => {
                    // Keep the original rhythm, but if we fell far behind, restart from now.
                    let late = now.saturating_duration_since(self.shown_until);
                    let base = if self.texture.is_none() || late > frame.delay {
                        now
                    } else {
                        self.shown_until
                    };
                    self.shown_until = base + frame.delay;
                    match &mut self.texture {
                        Some(tex) => tex.set(frame.image, Default::default()),
                        None => {
                            self.texture =
                                Some(ctx.load_texture("gif_frame", frame.image, Default::default()))
                        }
                    }
                }
                Ok(Msg::NotAnimated) => {
                    self.finished = true; // the ordinary still image stays on screen
                    return;
                }
                Ok(Msg::Error(e)) => {
                    self.error = Some(e);
                    return;
                }
                Err(mpsc::TryRecvError::Empty) => {}
                Err(mpsc::TryRecvError::Disconnected) => {
                    self.finished = true;
                    return;
                }
            }
        }

        // Wake up when the next frame is due (or soon, if the decoder hasn't delivered it yet).
        let wait = self.shown_until.saturating_duration_since(Instant::now());
        ctx.request_repaint_after(wait.max(Duration::from_millis(2)));
    }
}

impl Drop for AnimPlayer {
    fn drop(&mut self) {
        self.stop.store(true, Ordering::Relaxed);
    }
}

// ---------------------------------------------------------------------------------------------
// Decoder thread
// ---------------------------------------------------------------------------------------------

enum Pass {
    /// Reached the end of the animation after this many frames.
    Finished { frames: usize },
    /// A PNG or WebP that has no animation in it.
    NotAnimated,
    /// The player was closed.
    Stopped,
}

fn decode_thread(
    path: PathBuf,
    rotation: u8,
    tx: SyncSender<Msg>,
    stop: Arc<AtomicBool>,
    ctx: egui::Context,
) {
    let Some(format) = animation_format(&path) else {
        return;
    };
    loop {
        match decode_pass(&path, rotation, format, &tx, &stop, &ctx) {
            Ok(Pass::NotAnimated) => {
                let _ = tx.send(Msg::NotAnimated);
                ctx.request_repaint();
                return;
            }
            // A one-frame animation isn't animated: show it once and stop.
            Ok(Pass::Finished { frames }) if frames <= 1 => return,
            Ok(Pass::Finished { .. }) => {} // loop: decode again from the start
            Ok(Pass::Stopped) => return,
            Err(e) => {
                let _ = tx.send(Msg::Error(e));
                ctx.request_repaint();
                return;
            }
        }
    }
}

fn decode_pass(
    path: &Path,
    rotation: u8,
    format: AnimFormat,
    tx: &SyncSender<Msg>,
    stop: &AtomicBool,
    ctx: &egui::Context,
) -> Result<Pass, String> {
    let file = File::open(path).map_err(|e| e.to_string())?;
    let reader = BufReader::new(file);

    match format {
        AnimFormat::Gif => {
            let decoder = GifDecoder::new(reader).map_err(|e| e.to_string())?;
            send_frames(decoder.into_frames(), rotation, tx, stop, ctx)
        }
        AnimFormat::WebP => {
            let decoder = WebPDecoder::new(reader).map_err(|e| e.to_string())?;
            if !decoder.has_animation() {
                return Ok(Pass::NotAnimated);
            }
            send_frames(decoder.into_frames(), rotation, tx, stop, ctx)
        }
        AnimFormat::Png => {
            let decoder = PngDecoder::new(reader).map_err(|e| e.to_string())?;
            if !decoder.is_apng().map_err(|e| e.to_string())? {
                return Ok(Pass::NotAnimated);
            }
            let apng = decoder.apng().map_err(|e| e.to_string())?;
            send_frames(apng.into_frames(), rotation, tx, stop, ctx)
        }
    }
}

/// Sends every frame of one pass through the animation, stopping early if the player is closed.
fn send_frames(
    frames: Frames<'_>,
    rotation: u8,
    tx: &SyncSender<Msg>,
    stop: &AtomicBool,
    ctx: &egui::Context,
) -> Result<Pass, String> {
    let mut count = 0usize;
    for frame in frames {
        if stop.load(Ordering::Relaxed) {
            return Ok(Pass::Stopped);
        }
        let frame = frame.map_err(|e| e.to_string())?;
        let delay = frame_delay(&frame);
        let image = prepare(frame, rotation);
        if tx.send(Msg::Frame(AnimFrame { image, delay })).is_err() {
            return Ok(Pass::Stopped); // the player was dropped
        }
        ctx.request_repaint();
        count += 1;
    }
    Ok(Pass::Finished { frames: count })
}

/// How long to show a frame. Browsers treat very short delays (including 0) as 100 ms, so we do too.
fn frame_delay(frame: &Frame) -> Duration {
    let (numer, denom) = frame.delay().numer_denom_ms();
    let ms = numer.checked_div(denom).unwrap_or_default();
    Duration::from_millis(if ms <= 10 { 100 } else { ms as u64 })
}

/// Scales a huge frame down, applies the view-only rotation, and converts it for egui.
fn prepare(frame: Frame, rotation: u8) -> egui::ColorImage {
    let mut img = DynamicImage::ImageRgba8(frame.into_buffer());
    if img.width() > MAX_TEXTURE_SIDE || img.height() > MAX_TEXTURE_SIDE {
        img = img.thumbnail(MAX_TEXTURE_SIDE, MAX_TEXTURE_SIDE);
    }
    img = match rotation % 4 {
        1 => img.rotate90(),
        2 => img.rotate180(),
        3 => img.rotate270(),
        _ => img,
    };
    let rgba = img.to_rgba8();
    let size = [rgba.width() as usize, rgba.height() as usize];
    egui::ColorImage::from_rgba_unmultiplied(size, rgba.as_raw())
}

#[cfg(test)]
mod tests {
    use super::*;
    use image::codecs::gif::GifEncoder;
    use image::{Delay, Rgba, RgbaImage};
    use std::time::{SystemTime, UNIX_EPOCH};

    fn temp_dir(tag: &str) -> PathBuf {
        let nanos = SystemTime::now()
            .duration_since(UNIX_EPOCH)
            .unwrap()
            .as_nanos();
        let dir = std::env::temp_dir().join(format!(
            "media_viewer_gif_test_{tag}_{}_{nanos}",
            std::process::id()
        ));
        std::fs::create_dir_all(&dir).unwrap();
        dir
    }

    fn solid_frame(color: [u8; 4], delay_ms: u32) -> Frame {
        Frame::from_parts(
            RgbaImage::from_pixel(4, 4, Rgba(color)),
            0,
            0,
            Delay::from_numer_denom_ms(delay_ms, 1),
        )
    }

    fn write_gif(path: &Path, frames: Vec<Frame>) {
        let file = File::create(path).unwrap();
        let mut encoder = GifEncoder::new(file);
        encoder.encode_frames(frames).unwrap();
    }

    fn next_frame(player: &AnimPlayer) -> AnimFrame {
        match player.rx.recv_timeout(Duration::from_secs(5)) {
            Ok(Msg::Frame(f)) => f,
            Ok(Msg::Error(e)) => panic!("decode error: {e}"),
            Ok(Msg::NotAnimated) => panic!("not animated"),
            Err(e) => panic!("no frame arrived: {e}"),
        }
    }

    #[test]
    fn very_short_delays_are_stretched_to_100_ms() {
        assert_eq!(
            frame_delay(&solid_frame([0, 0, 0, 255], 0)),
            Duration::from_millis(100)
        );
        assert_eq!(
            frame_delay(&solid_frame([0, 0, 0, 255], 10)),
            Duration::from_millis(100)
        );
        assert_eq!(
            frame_delay(&solid_frame([0, 0, 0, 255], 40)),
            Duration::from_millis(40)
        );
    }

    #[test]
    fn detects_gif_files_by_extension() {
        assert!(is_gif(Path::new("a.gif")));
        assert!(is_gif(Path::new("A.GIF")));
        assert!(!is_gif(Path::new("a.png")));
        assert!(!is_gif(Path::new("gif")));
    }

    #[test]
    fn plays_all_frames_in_order_and_loops() {
        let dir = temp_dir("loop");
        let path = dir.join("t.gif");
        write_gif(
            &path,
            vec![
                solid_frame([255, 0, 0, 255], 100),
                solid_frame([0, 255, 0, 255], 100),
                solid_frame([0, 0, 255, 255], 100),
            ],
        );

        let player = AnimPlayer::open(&path, 0, &egui::Context::default());
        let frames: Vec<AnimFrame> = (0..4).map(|_| next_frame(&player)).collect();

        assert_eq!(frames[0].image.resolution(), [4, 4]);
        assert_eq!(frames[0].delay, Duration::from_millis(100));
        assert_ne!(frames[0].image.pixels()[0], frames[1].image.pixels()[0]);
        assert_ne!(frames[1].image.pixels()[0], frames[2].image.pixels()[0]);
        // The fourth frame is the first one again: the GIF looped.
        assert_eq!(frames[3].image.pixels()[0], frames[0].image.pixels()[0]);

        drop(player);
        std::fs::remove_dir_all(&dir).unwrap();
    }

    #[test]
    fn a_one_frame_gif_is_shown_once_and_stops() {
        let dir = temp_dir("single");
        let path = dir.join("one.gif");
        write_gif(&path, vec![solid_frame([255, 0, 0, 255], 100)]);

        let player = AnimPlayer::open(&path, 0, &egui::Context::default());
        let _first = next_frame(&player);

        // The decoder thread ends, so the channel closes instead of producing more frames.
        assert!(matches!(
            player.rx.recv_timeout(Duration::from_secs(2)),
            Err(mpsc::RecvTimeoutError::Disconnected)
        ));

        drop(player);
        std::fs::remove_dir_all(&dir).unwrap();
    }

    #[test]
    fn rotation_is_applied_to_every_frame() {
        let dir = temp_dir("rotate");
        let path = dir.join("wide.gif");
        let wide = |color| {
            Frame::from_parts(
                RgbaImage::from_pixel(6, 2, Rgba(color)),
                0,
                0,
                Delay::from_numer_denom_ms(100, 1),
            )
        };
        write_gif(&path, vec![wide([255, 0, 0, 255]), wide([0, 255, 0, 255])]);

        let player = AnimPlayer::open(&path, 1, &egui::Context::default());
        let frame = next_frame(&player);

        assert_eq!(frame.image.resolution(), [2, 6]); // 6x2 turned a quarter turn

        drop(player);
        std::fs::remove_dir_all(&dir).unwrap();
    }

    // Tiny files made with an independent encoder (Pillow) and checked there: a 2-frame APNG
    // (red, green), a 3-frame animated WebP (red, green, blue), and a still WebP.
    const APNG_2_FRAMES: &[u8] = &[
        0x89, 0x50, 0x4e, 0x47, 0x0d, 0x0a, 0x1a, 0x0a, 0x00, 0x00, 0x00, 0x0d, 0x49, 0x48, 0x44,
        0x52, 0x00, 0x00, 0x00, 0x04, 0x00, 0x00, 0x00, 0x04, 0x08, 0x06, 0x00, 0x00, 0x00, 0xa9,
        0xf1, 0x9e, 0x7e, 0x00, 0x00, 0x00, 0x08, 0x61, 0x63, 0x54, 0x4c, 0x00, 0x00, 0x00, 0x02,
        0x00, 0x00, 0x00, 0x00, 0xf3, 0x8d, 0x93, 0x70, 0x00, 0x00, 0x00, 0x1a, 0x66, 0x63, 0x54,
        0x4c, 0x00, 0x00, 0x00, 0x00, 0x00, 0x00, 0x00, 0x04, 0x00, 0x00, 0x00, 0x04, 0x00, 0x00,
        0x00, 0x00, 0x00, 0x00, 0x00, 0x00, 0x00, 0x01, 0x00, 0x0a, 0x00, 0x00, 0x57, 0x72, 0x03,
        0xe1, 0x00, 0x00, 0x00, 0x15, 0x49, 0x44, 0x41, 0x54, 0x78, 0x9c, 0x63, 0xfc, 0xcf, 0xc0,
        0xf0, 0x9f, 0x01, 0x09, 0x30, 0x31, 0xa0, 0x01, 0xc2, 0x02, 0x00, 0x83, 0xd1, 0x02, 0x06,
        0x02, 0x90, 0xef, 0x58, 0x00, 0x00, 0x00, 0x1a, 0x66, 0x63, 0x54, 0x4c, 0x00, 0x00, 0x00,
        0x01, 0x00, 0x00, 0x00, 0x04, 0x00, 0x00, 0x00, 0x04, 0x00, 0x00, 0x00, 0x00, 0x00, 0x00,
        0x00, 0x00, 0x00, 0x01, 0x00, 0x0a, 0x00, 0x00, 0xcc, 0x01, 0xe9, 0x35, 0x00, 0x00, 0x00,
        0x19, 0x66, 0x64, 0x41, 0x54, 0x00, 0x00, 0x00, 0x02, 0x78, 0x9c, 0x63, 0x64, 0xf8, 0xcf,
        0xf0, 0x9f, 0x01, 0x09, 0x30, 0x31, 0xa0, 0x01, 0xc2, 0x02, 0x00, 0x82, 0xd2, 0x02, 0x06,
        0x4c, 0x70, 0x9d, 0xa6, 0x00, 0x00, 0x00, 0x00, 0x49, 0x45, 0x4e, 0x44, 0xae, 0x42, 0x60,
        0x82,
    ];
    const WEBP_3_FRAMES: &[u8] = &[
        0x52, 0x49, 0x46, 0x46, 0xb4, 0x00, 0x00, 0x00, 0x57, 0x45, 0x42, 0x50, 0x56, 0x50, 0x38,
        0x58, 0x0a, 0x00, 0x00, 0x00, 0x02, 0x00, 0x00, 0x00, 0x03, 0x00, 0x00, 0x03, 0x00, 0x00,
        0x41, 0x4e, 0x49, 0x4d, 0x06, 0x00, 0x00, 0x00, 0x00, 0x00, 0x00, 0x00, 0x00, 0x00, 0x41,
        0x4e, 0x4d, 0x46, 0x28, 0x00, 0x00, 0x00, 0x00, 0x00, 0x00, 0x00, 0x00, 0x00, 0x03, 0x00,
        0x00, 0x03, 0x00, 0x00, 0x64, 0x00, 0x00, 0x02, 0x56, 0x50, 0x38, 0x4c, 0x0f, 0x00, 0x00,
        0x00, 0x2f, 0x03, 0xc0, 0x00, 0x00, 0x07, 0x10, 0xfd, 0x8f, 0xfe, 0x07, 0x22, 0xa2, 0xff,
        0x01, 0x00, 0x41, 0x4e, 0x4d, 0x46, 0x28, 0x00, 0x00, 0x00, 0x00, 0x00, 0x00, 0x00, 0x00,
        0x00, 0x03, 0x00, 0x00, 0x03, 0x00, 0x00, 0x64, 0x00, 0x00, 0x00, 0x56, 0x50, 0x38, 0x4c,
        0x0f, 0x00, 0x00, 0x00, 0x2f, 0x03, 0xc0, 0x00, 0x00, 0x07, 0xd0, 0xff, 0x88, 0xfe, 0x07,
        0x22, 0xa2, 0xff, 0x01, 0x00, 0x41, 0x4e, 0x4d, 0x46, 0x28, 0x00, 0x00, 0x00, 0x00, 0x00,
        0x00, 0x00, 0x00, 0x00, 0x03, 0x00, 0x00, 0x03, 0x00, 0x00, 0x64, 0x00, 0x00, 0x00, 0x56,
        0x50, 0x38, 0x4c, 0x0f, 0x00, 0x00, 0x00, 0x2f, 0x03, 0xc0, 0x00, 0x00, 0x07, 0x10, 0xd1,
        0xff, 0xfe, 0x07, 0x22, 0xa2, 0xff, 0x01, 0x00,
    ];
    const WEBP_STILL: &[u8] = &[
        0x52, 0x49, 0x46, 0x46, 0x1c, 0x00, 0x00, 0x00, 0x57, 0x45, 0x42, 0x50, 0x56, 0x50, 0x38,
        0x4c, 0x0f, 0x00, 0x00, 0x00, 0x2f, 0x03, 0xc0, 0x00, 0x00, 0x07, 0x10, 0xfd, 0x8f, 0xfe,
        0x07, 0x22, 0xa2, 0xff, 0x01, 0x00,
    ];

    fn write_bytes(path: &Path, bytes: &[u8]) {
        std::fs::write(path, bytes).unwrap();
    }

    #[test]
    fn picks_the_animation_format_from_the_extension() {
        assert_eq!(animation_format(Path::new("a.gif")), Some(AnimFormat::Gif));
        assert_eq!(
            animation_format(Path::new("a.WEBP")),
            Some(AnimFormat::WebP)
        );
        assert_eq!(animation_format(Path::new("a.png")), Some(AnimFormat::Png));
        assert_eq!(animation_format(Path::new("a.jpg")), None);
        assert_eq!(animation_format(Path::new("png")), None);
    }

    #[test]
    fn plays_an_animated_png_and_loops() {
        let dir = temp_dir("apng");
        let path = dir.join("t.png");
        write_bytes(&path, APNG_2_FRAMES);

        let player = AnimPlayer::open(&path, 0, &egui::Context::default());
        let frames: Vec<AnimFrame> = (0..3).map(|_| next_frame(&player)).collect();

        assert_ne!(frames[0].image.pixels()[0], frames[1].image.pixels()[0]);
        assert_eq!(frames[2].image.pixels()[0], frames[0].image.pixels()[0]); // looped

        drop(player);
        std::fs::remove_dir_all(&dir).unwrap();
    }

    #[test]
    fn plays_an_animated_webp_and_loops() {
        let dir = temp_dir("awebp");
        let path = dir.join("t.webp");
        write_bytes(&path, WEBP_3_FRAMES);

        let player = AnimPlayer::open(&path, 0, &egui::Context::default());
        let frames: Vec<AnimFrame> = (0..4).map(|_| next_frame(&player)).collect();

        assert_ne!(frames[0].image.pixels()[0], frames[1].image.pixels()[0]);
        assert_ne!(frames[1].image.pixels()[0], frames[2].image.pixels()[0]);
        assert_eq!(frames[3].image.pixels()[0], frames[0].image.pixels()[0]); // looped

        drop(player);
        std::fs::remove_dir_all(&dir).unwrap();
    }

    #[test]
    fn a_still_png_is_reported_as_not_animated() {
        let dir = temp_dir("stillpng");
        let path = dir.join("still.png");
        image::RgbImage::new(4, 4).save(&path).unwrap();

        let player = AnimPlayer::open(&path, 0, &egui::Context::default());

        assert!(matches!(
            player.rx.recv_timeout(Duration::from_secs(5)),
            Ok(Msg::NotAnimated)
        ));
        drop(player);
        std::fs::remove_dir_all(&dir).unwrap();
    }

    #[test]
    fn a_still_webp_is_reported_as_not_animated() {
        let dir = temp_dir("stillwebp");
        let path = dir.join("still.webp");
        write_bytes(&path, WEBP_STILL);

        let player = AnimPlayer::open(&path, 0, &egui::Context::default());

        assert!(matches!(
            player.rx.recv_timeout(Duration::from_secs(5)),
            Ok(Msg::NotAnimated)
        ));
        drop(player);
        std::fs::remove_dir_all(&dir).unwrap();
    }
}
