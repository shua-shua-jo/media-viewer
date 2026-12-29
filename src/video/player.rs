//! FFmpeg-based video player (picture and sound).
//!
//! A background thread reads the file, decodes frames, converts them to RGBA and sends them over a
//! small bounded channel. The UI thread owns the playback clock: each frame it shows the newest
//! frame whose timestamp has been reached. Pausing simply stops the clock; the decoder then blocks
//! because the channel is full, so a paused video uses almost no CPU.

use super::{audio, orient, pcm};
use crate::config::{
    AUDIO_RESYNC_SECS, AUDIO_START_WAIT_SECS, VIDEO_AUTOPLAY, VIDEO_MAX_WIDTH, VIDEO_QUEUE_LEN,
    VIDEO_VOLUME_HOVER_MARGIN, VIDEO_VOLUME_SLIDER_LENGTH,
};
use crate::widgets::{
    PlayIcon, hover_zone, loading_message, loop_button, play_button, speaker_button,
};
use std::path::{Path, PathBuf};
use std::sync::Arc;
use std::sync::atomic::{AtomicBool, AtomicU8, Ordering};
use std::sync::mpsc::{self, Receiver, Sender, SyncSender};
use std::thread;
use std::time::{Duration, Instant};

use eframe::egui;
use ffmpeg_next as ffmpeg;
// ---------------------------------------------------------------------------------------------
// Messages between the decoder thread and the UI
// ---------------------------------------------------------------------------------------------

/// Whether videos start over when they end. Shared by every player until the app closes.
static LOOPING: AtomicBool = AtomicBool::new(false);

struct Frame {
    image: egui::ColorImage,
    /// Presentation time in seconds.
    pts: f64,
    /// Which seek this frame belongs to; frames from before the latest seek are ignored.
    serial: u32,
}

enum Msg {
    Info { duration: f64 },
    Frame(Frame),
    Ended { serial: u32 },
    Error(String),
}

enum Cmd {
    Seek { target: f64, serial: u32 },
}

// ---------------------------------------------------------------------------------------------
// Playback clock
// ---------------------------------------------------------------------------------------------

struct Clock {
    playing: bool,
    /// Media time (seconds) at the moment `anchor` was taken.
    base: f64,
    anchor: Instant,
}

impl Clock {
    fn new(playing: bool) -> Self {
        Clock {
            playing,
            base: 0.0,
            anchor: Instant::now(),
        }
    }

    fn now(&self) -> f64 {
        if self.playing {
            self.base + self.anchor.elapsed().as_secs_f64()
        } else {
            self.base
        }
    }

    fn set(&mut self, media_time: f64) {
        self.base = media_time;
        self.anchor = Instant::now();
    }

    fn play(&mut self) {
        if !self.playing {
            self.anchor = Instant::now();
            self.playing = true;
        }
    }

    fn pause(&mut self) {
        if self.playing {
            self.base = self.now();
            self.playing = false;
        }
    }
}

// ---------------------------------------------------------------------------------------------
// The player (UI side)
// ---------------------------------------------------------------------------------------------

pub struct Player {
    path: PathBuf,
    rx: Receiver<Msg>,
    cmd_tx: Sender<Cmd>,
    stop: Arc<AtomicBool>,
    /// Quarter turns clockwise the picture is drawn at, worked out by the decoder thread.
    rotation: Arc<AtomicU8>,
    serial: u32,
    texture: Option<egui::TextureHandle>,
    /// A decoded frame waiting for its display time.
    pending: Option<Frame>,
    clock: Clock,
    /// True until the first frame after opening/seeking arrives; the clock is then synced to it.
    awaiting_anchor: bool,
    /// The decoder has delivered its last frame for the current serial.
    stream_ended: bool,
    /// The last frame has been shown.
    ended: bool,
    position: f64,
    duration: f64,
    error: Option<String>,
    /// Slider value while the user is dragging the seek bar.
    scrub: Option<f64>,
    /// State shared with the audio thread (position heard, paused, seek serial).
    audio: Arc<audio::AudioShared>,
    /// Sends seeks to the audio thread.
    audio_tx: Sender<audio::Cmd>,
    /// True while the volume slider is showing (the pointer is on the speaker or the slider).
    volume_open: bool,
    /// Where the volume panel was drawn last frame (so the pointer can be kept "inside" it).
    volume_panel: Option<egui::Rect>,
    /// True while the volume slider is being dragged, so the panel stays open if the pointer strays.
    volume_dragging: bool,
    /// Quarter turns the user added with L / R (view only), on top of `rotation`.
    extra_turns: u8,
    /// When the player was created, so the start-up wait for sound can time out.
    opened: Instant,
}

impl Player {
    pub fn open(path: &Path, ctx: &egui::Context) -> Result<Player, String> {
        let (tx, rx) = mpsc::sync_channel::<Msg>(VIDEO_QUEUE_LEN);
        let (cmd_tx, cmd_rx) = mpsc::channel::<Cmd>();
        let stop = Arc::new(AtomicBool::new(false));
        let audio = Arc::new(audio::AudioShared::new());
        let audio_tx = audio::spawn(path, Arc::clone(&audio), Arc::clone(&stop));
        let rotation = Arc::new(AtomicU8::new(0));

        {
            let path = path.to_path_buf();
            let stop = Arc::clone(&stop);
            let rotation = Arc::clone(&rotation);
            let ctx = ctx.clone();
            thread::spawn(move || decode_thread(path, tx, cmd_rx, stop, rotation, ctx));
        }

        Ok(Player {
            path: path.to_path_buf(),
            rx,
            cmd_tx,
            stop,
            rotation,
            serial: 0,
            texture: None,
            pending: None,
            clock: Clock::new(VIDEO_AUTOPLAY),
            awaiting_anchor: true,
            stream_ended: false,
            ended: false,
            position: 0.0,
            duration: 0.0,
            error: None,
            scrub: None,
            audio,
            audio_tx,
            volume_open: false,
            volume_panel: None,
            volume_dragging: false,
            extra_turns: 0,
            opened: Instant::now(),
        })
    }

    pub fn path(&self) -> &Path {
        &self.path
    }

    /// The user's own view rotation for this video, in quarter turns clockwise.
    pub fn set_extra_turns(&mut self, turns: u8) {
        self.extra_turns = turns % 4;
    }

    /// Play / pause (or replay if the video has finished).
    pub fn toggle_pause(&mut self) {
        if self.ended {
            self.seek(0.0);
            self.clock.play();
        } else if self.clock.playing {
            self.clock.pause();
        } else {
            self.clock.play();
        }
    }

    /// Jumps `secs` forward (or back, if negative).
    pub fn seek_by(&mut self, secs: f64) {
        // Until the length is known, any seek would be clamped to the start.
        if self.duration > 0.0 {
            self.seek(self.position + secs);
        }
    }

    /// Raises or lowers the volume. Muted counts as zero, like the slider.
    pub fn change_volume(&mut self, delta: f32) {
        let old = audio::effective_volume();
        if delta < 0.0 && old <= 0.0 {
            return; // stay muted, and keep the remembered level
        }
        audio::set_volume((old + delta).clamp(0.0, 1.0));
        audio::set_muted(false);
    }

    pub fn toggle_loop(&mut self) {
        LOOPING.fetch_xor(true, Ordering::Relaxed);
    }

    fn seek(&mut self, target: f64) {
        let target = target.clamp(0.0, self.duration.max(0.0));
        self.serial = self.serial.wrapping_add(1);
        let _ = self.cmd_tx.send(Cmd::Seek {
            target,
            serial: self.serial,
        });
        self.audio.begin_seek(self.serial);
        let _ = self.audio_tx.send(audio::Cmd::Seek {
            target,
            serial: self.serial,
        });
        // Throw away queued frames (this also unblocks a decoder that is waiting to send).
        while let Ok(msg) = self.rx.try_recv() {
            match msg {
                Msg::Info { duration } => self.duration = duration,
                Msg::Error(e) => self.error = Some(e),
                _ => {}
            }
        }
        self.pending = None;
        self.awaiting_anchor = true;
        self.stream_ended = false;
        self.ended = false;
        self.position = target;
        self.clock.set(target);
    }

    /// Draws the video and its controls, and advances playback.
    pub fn show(&mut self, ui: &mut egui::Ui) {
        let ctx = ui.ctx().clone();
        self.pump(&ctx);
        // M mutes, unless a text box (such as "go to number") has the keyboard.
        if !ctx.egui_wants_keyboard_input() && ctx.input(|i| i.key_pressed(egui::Key::M)) {
            audio::toggle_mute();
        }
        // Sound waits for the first picture, and stops whenever the clock does.
        self.audio
            .set_paused(!self.clock.playing || self.ended || self.awaiting_anchor);
        if let Some(err) = self.error.clone() {
            ui.vertical_centered(|ui| {
                ui.add_space(ui.available_height() / 3.0);
                ui.heading("🎬 Video");
                ui.label(format!("Could not play this video: {err}"));
                if ui.button("Play in default player").clicked() {
                    let _ = open::that(&self.path);
                }
            });
            return;
        }

        let turns = (self.rotation.load(Ordering::Relaxed) + self.extra_turns) % 4;
        ui.vertical(|ui| {
            let controls_height = 36.0;
            let image_height = (ui.available_height() - controls_height).max(40.0);
            ui.allocate_ui(egui::vec2(ui.available_width(), image_height), |ui| {
                match &self.texture {
                    // Normal videos keep the exact drawing code they had before.
                    Some(tex) if turns == 0 => {
                        ui.centered_and_justified(|ui| {
                            let sized = egui::load::SizedTexture::from_handle(tex);
                            ui.add(egui::Image::new(sized).shrink_to_fit());
                        });
                    }
                    Some(tex) => draw_rotated(ui, tex, turns),
                    None => loading_message(ui, "Loading video…"),
                }
            });
            if self.texture.is_some() {
                self.controls(ui);
            }
        });

        self.schedule_repaint(&ctx);
    }

    fn controls(&mut self, ui: &mut egui::Ui) {
        let sound = self.audio.is_ready();
        let mut speaker = None;
        ui.horizontal(|ui| {
            let (icon, tip) = if self.ended {
                (PlayIcon::Replay, "Replay (Space)")
            } else if self.clock.playing {
                (PlayIcon::Pause, "Pause (Space)")
            } else {
                (PlayIcon::Play, "Play (Space)")
            };
            if play_button(ui, icon, tip).clicked() {
                self.toggle_pause();
            }

            // Everything else is laid out from the right edge: the speaker and the time sit flush
            // right, and the seek bar takes all the space left in between.
            ui.with_layout(egui::Layout::right_to_left(egui::Align::Center), |ui| {
                if sound {
                    let icon = speaker_button(ui, audio::effective_volume(), "Mute / unmute (M)");
                    if icon.clicked() {
                        audio::toggle_mute();
                    }
                    speaker = Some(icon.rect);
                }

                let looping = LOOPING.load(Ordering::Relaxed);
                let tip = if looping {
                    "Loop: on (O)"
                } else {
                    "Loop: off (O)"
                };
                if loop_button(ui, looping, tip).clicked() {
                    self.toggle_loop();
                }

                // The time gets a fixed width (sized for the video's length), so the seek bar
                // doesn't change size as the digits tick over.
                let mut t = self.scrub.unwrap_or(self.position);
                let widest = format!("{0} / {0}", fmt_time(self.duration));
                let font = egui::TextStyle::Body.resolve(ui.style());
                let time_width = ui
                    .painter()
                    .layout_no_wrap(widest, font, ui.visuals().text_color())
                    .size()
                    .x
                    + 8.0;
                ui.add_sized(
                    egui::vec2(time_width, ui.spacing().interact_size.y),
                    egui::Label::new(format!("{} / {}", fmt_time(t), fmt_time(self.duration))),
                );

                if self.duration > 0.0 {
                    ui.spacing_mut().slider_width =
                        (ui.available_width() - ui.spacing().item_spacing.x).max(60.0);
                    let resp =
                        ui.add(egui::Slider::new(&mut t, 0.0..=self.duration).show_value(false));
                    if resp.changed() {
                        self.scrub = Some(t);
                    }
                    // Seek when the drag ends (or for a keyboard/click change that isn't a drag).
                    if (resp.drag_stopped() || (resp.changed() && !resp.dragged()))
                        && let Some(target) = self.scrub.take()
                    {
                        self.seek(target);
                    }
                }
            });
        });

        match speaker {
            Some(icon) => self.update_volume_panel(ui.ctx(), icon),
            None => {
                // No sound (any more): nothing to adjust.
                self.volume_open = false;
                self.volume_panel = None;
                self.volume_dragging = false;
            }
        }
    }

    /// Shows the volume slider in a floating panel above the speaker while the pointer is on the
    /// speaker, on the panel, or in the margin around them (it stays open during a drag too).
    fn update_volume_panel(&mut self, ctx: &egui::Context, icon: egui::Rect) {
        let panel = if self.volume_open {
            self.volume_panel
        } else {
            None
        };
        let zone = hover_zone(icon, panel, VIDEO_VOLUME_HOVER_MARGIN);
        let hovering = ctx
            .input(|i| i.pointer.hover_pos())
            .is_some_and(|p| zone.contains(p));

        self.volume_open = hovering || self.volume_dragging;
        if !self.volume_open {
            self.volume_panel = None;
            self.volume_dragging = false;
            return;
        }

        let mut dragging = false;
        let shown = egui::Area::new(egui::Id::unique("video_volume"))
            .order(egui::Order::Foreground)
            .fixed_pos(icon.center_top() - egui::vec2(0.0, 6.0))
            .pivot(egui::Align2::CENTER_BOTTOM)
            .show(ctx, |ui| {
                egui::Frame::popup(ui.style()).show(ui, |ui| {
                    ui.spacing_mut().slider_width = VIDEO_VOLUME_SLIDER_LENGTH;
                    // Muted shows as zero: the handle sits at the left.
                    let mut level = audio::effective_volume();
                    let resp = ui.add(
                        egui::Slider::new(&mut level, 0.0..=1.0)
                            .vertical()
                            .show_value(false),
                    );
                    if resp.changed() {
                        audio::set_volume(level);
                        audio::set_muted(false);
                    }
                    dragging = resp.dragged();
                });
            });
        self.volume_panel = Some(shown.response.rect);
        self.volume_dragging = dragging;
    }

    /// Takes everything the decoder has produced and shows the newest frame that is due.
    fn pump(&mut self, ctx: &egui::Context) {
        // The sound is the master clock: if the picture has drifted from it, follow the sound.
        if self.clock.playing
            && !self.awaiting_anchor
            && let Some(heard) = self.audio.position()
            && let Some(target) = pcm::resync_target(self.clock.now(), heard, AUDIO_RESYNC_SECS)
        {
            self.clock.set(target);
        }
        let mut latest: Option<Frame> = None;

        loop {
            if self.pending.is_none() {
                match self.rx.try_recv() {
                    Ok(Msg::Info { duration }) => {
                        self.duration = duration;
                        continue;
                    }
                    Ok(Msg::Error(e)) => {
                        self.error = Some(e);
                        break;
                    }
                    Ok(Msg::Ended { serial }) => {
                        if serial == self.serial {
                            self.stream_ended = true;
                        }
                        continue;
                    }
                    Ok(Msg::Frame(f)) => {
                        if f.serial == self.serial {
                            self.pending = Some(f);
                        }
                        continue;
                    }
                    Err(_) => break, // nothing more right now
                }
            }

            let Some(f) = &self.pending else { break };
            if self.awaiting_anchor {
                // At the very start, wait for the sound card (the first time it can take a
                // second), so picture and sound begin together instead of the picture running
                // ahead and then being pulled back when the sound finally starts.
                if self.audio.is_starting()
                    && self.opened.elapsed().as_secs_f64() < AUDIO_START_WAIT_SECS
                {
                    break;
                }
                self.clock.set(f.pts);
                self.awaiting_anchor = false;
            }
            if f.pts <= self.clock.now() + 0.002 {
                // Due. If several are due (we're behind), only the newest is drawn.
                latest = self.pending.take();
            } else {
                break;
            }
        }

        if let Some(f) = latest {
            self.position = f.pts;
            match &mut self.texture {
                Some(tex) => tex.set(f.image, Default::default()),
                None => {
                    self.texture =
                        Some(ctx.load_texture("video_frame", f.image, Default::default()))
                }
            }
        }

        if self.stream_ended && self.pending.is_none() && !self.ended {
            // Only while playing, so seeking to the end of a paused video stays there.
            // `position > 0` avoids restarting forever if nothing ever gets past the start.
            if LOOPING.load(Ordering::Relaxed) && self.clock.playing && self.position > 0.0 {
                self.seek(0.0);
            } else {
                self.ended = true;
                self.clock.pause();
            }
        }
    }

    fn schedule_repaint(&self, ctx: &egui::Context) {
        if self.clock.playing && !self.ended {
            let wait = match &self.pending {
                Some(f) => (f.pts - self.clock.now()).max(0.0),
                None => 0.005,
            };
            ctx.request_repaint_after(Duration::from_secs_f64(wait.clamp(0.001, 0.05)));
        }
    }
}

impl Drop for Player {
    fn drop(&mut self) {
        // The decoder thread notices this (or the closed channel) and exits.
        self.stop.store(true, Ordering::Relaxed);
    }
}

fn fmt_time(secs: f64) -> String {
    let s = secs.max(0.0) as u64;
    if s >= 3600 {
        format!("{}:{:02}:{:02}", s / 3600, (s / 60) % 60, s % 60)
    } else {
        format!("{}:{:02}", s / 60, s % 60)
    }
}

/// Draws the frame turned `turns` quarter turns clockwise, as large as fits in the area left
/// (never enlarged). It is drawn as a textured rectangle with rotated texture coordinates, so
/// the picture is not copied or re-uploaded.
fn draw_rotated(ui: &mut egui::Ui, tex: &egui::TextureHandle, turns: u8) {
    let area = ui.available_rect_before_wrap();
    ui.allocate_rect(area, egui::Sense::hover());

    let tex_size = tex.resolution_vec2();
    let shown = orient::display_size((tex_size.x, tex_size.y), turns);
    let (w, h) = orient::fit_inside(shown, (area.width(), area.height()));
    let rect = egui::Rect::from_center_size(area.center(), egui::vec2(w, h));
    if !ui.is_rect_visible(rect) {
        return;
    }

    let corners = [
        rect.left_top(),
        rect.right_top(),
        rect.right_bottom(),
        rect.left_bottom(),
    ];
    let mut mesh = egui::Mesh::with_texture(tex.id());
    for (pos, uv) in corners.into_iter().zip(orient::uv_corners(turns)) {
        mesh.vertices.push(egui::epaint::Vertex {
            pos,
            uv: egui::pos2(uv[0], uv[1]),
            color: egui::Color32::WHITE,
        });
    }
    mesh.indices.extend_from_slice(&[0, 1, 2, 0, 2, 3]);
    ui.painter().add(egui::Shape::mesh(mesh));
}

// ---------------------------------------------------------------------------------------------
// Decoder thread
// ---------------------------------------------------------------------------------------------

fn err<E: std::fmt::Display>(e: E) -> String {
    e.to_string()
}

struct Pipeline {
    input: ffmpeg::format::context::Input,
    decoder: ffmpeg::decoder::Video,
    scaler: ffmpeg::software::scaling::Context,
    v_index: usize,
    /// Seconds per timestamp unit of the video stream.
    time_base: f64,
    serial: u32,
    /// After a seek, frames earlier than this are decoded but not shown.
    skip_until: Option<f64>,
    frame: ffmpeg::frame::Video,
    rgba: ffmpeg::frame::Video,
    /// Quarter turns clockwise the picture must be shown at; shared with the UI.
    rotation: Arc<AtomicU8>,
    /// Rotation from the old `rotate` metadata tag, used when frames carry no display matrix.
    tag_rotation: Option<u8>,
    /// True once the rotation has been worked out from the first decoded frame.
    rotation_known: bool,
}

impl Pipeline {
    /// Sends every frame the decoder currently has. Returns false if the player was closed.
    fn drain(&mut self, tx: &SyncSender<Msg>, ctx: &egui::Context) -> Result<bool, String> {
        while self.decoder.receive_frame(&mut self.frame).is_ok() {
            if !self.rotation_known {
                // Phones store the turn as a "display matrix" that decoders attach to each frame.
                let turns = self
                    .frame
                    .side_data(ffmpeg::frame::side_data::Type::DisplayMatrix)
                    .and_then(|sd| orient::matrix_from_bytes(sd.data()))
                    .and_then(orient::quarter_turns_from_matrix)
                    .or(self.tag_rotation)
                    .unwrap_or(0);
                self.rotation.store(turns, Ordering::Relaxed);
                self.rotation_known = true;
            }
            let ts = self.frame.timestamp().or(self.frame.pts()).unwrap_or(0);
            let pts = ts as f64 * self.time_base;

            if let Some(target) = self.skip_until {
                if pts + 0.001 < target {
                    continue;
                }
                self.skip_until = None;
            }

            self.scaler.run(&self.frame, &mut self.rgba).map_err(err)?;
            let image = to_color_image(&self.rgba);
            let msg = Msg::Frame(Frame {
                image,
                pts,
                serial: self.serial,
            });
            if tx.send(msg).is_err() {
                return Ok(false);
            }
            ctx.request_repaint();
        }
        Ok(true)
    }
}

fn to_color_image(frame: &ffmpeg::frame::Video) -> egui::ColorImage {
    let (w, h) = (frame.width() as usize, frame.height() as usize);
    let stride = frame.stride(0);
    let data = frame.data(0);
    let mut buf = Vec::with_capacity(w * h * 4);
    for row in 0..h {
        let start = row * stride;
        buf.extend_from_slice(&data[start..start + w * 4]);
    }
    egui::ColorImage::from_rgba_unmultiplied([w, h], &buf)
}

fn decode_thread(
    path: PathBuf,
    tx: SyncSender<Msg>,
    cmd_rx: Receiver<Cmd>,
    stop: Arc<AtomicBool>,
    rotation: Arc<AtomicU8>,
    ctx: egui::Context,
) {
    if let Err(e) = decode_loop(&path, &tx, &cmd_rx, &stop, rotation, &ctx) {
        let _ = tx.send(Msg::Error(e));
        ctx.request_repaint();
    }
}

fn decode_loop(
    path: &Path,
    tx: &SyncSender<Msg>,
    cmd_rx: &Receiver<Cmd>,
    stop: &AtomicBool,
    rotation: Arc<AtomicU8>,
    ctx: &egui::Context,
) -> Result<(), String> {
    ffmpeg::init().map_err(err)?;
    let input = super::open_local(path).map_err(err)?;
    let duration = (input.duration() as f64 / 1_000_000.0).max(0.0);

    let (v_index, time_base, tag_rotation, decoder) = {
        let stream = input
            .streams()
            .best(ffmpeg::media::Type::Video)
            .ok_or("no video stream found")?;
        let tb = stream.time_base();
        let tag_rotation = stream
            .metadata()
            .get("rotate")
            .and_then(orient::quarter_turns_from_tag);
        let codec_ctx =
            ffmpeg::codec::context::Context::from_parameters(stream.parameters()).map_err(err)?;
        let decoder = codec_ctx.decoder().video().map_err(err)?;
        (
            stream.index(),
            tb.numerator() as f64 / tb.denominator().max(1) as f64,
            tag_rotation,
            decoder,
        )
    };

    // Scale big videos down while converting, to save CPU and memory.
    let (sw, sh) = (decoder.width(), decoder.height());
    let (dw, dh) = if sw > VIDEO_MAX_WIDTH {
        let h = (sh as u64 * VIDEO_MAX_WIDTH as u64 / sw as u64) as u32;
        (VIDEO_MAX_WIDTH, h.max(2))
    } else {
        (sw, sh)
    };
    let scaler = ffmpeg::software::scaling::Context::get(
        decoder.format(),
        sw,
        sh,
        ffmpeg::format::Pixel::RGBA,
        dw,
        dh,
        ffmpeg::software::scaling::flag::Flags::BILINEAR,
    )
    .map_err(err)?;

    if tx.send(Msg::Info { duration }).is_err() {
        return Ok(());
    }

    let mut p = Pipeline {
        input,
        decoder,
        scaler,
        v_index,
        time_base,
        serial: 0,
        skip_until: None,
        frame: ffmpeg::frame::Video::empty(),
        rgba: ffmpeg::frame::Video::empty(),
        rotation,
        tag_rotation,
        rotation_known: false,
    };

    let mut packet = ffmpeg::Packet::empty();
    let mut at_end = false;
    let mut next_cmd: Option<Cmd> = None;

    loop {
        if stop.load(Ordering::Relaxed) {
            return Ok(());
        }

        // Newest command wins.
        let mut cmd = next_cmd.take();
        while let Ok(c) = cmd_rx.try_recv() {
            cmd = Some(c);
        }
        if let Some(Cmd::Seek { target, serial }) = cmd {
            let ts = (target * 1_000_000.0) as i64;
            let _ = p.input.seek(ts, ..ts); // if the file can't seek, just keep playing
            p.decoder.flush();
            p.serial = serial;
            p.skip_until = Some(target);
            at_end = false;
        }

        if at_end {
            // Finished: wait for a seek (replay) or for the player to close.
            match cmd_rx.recv_timeout(Duration::from_millis(100)) {
                Ok(c) => next_cmd = Some(c),
                Err(mpsc::RecvTimeoutError::Timeout) => {}
                Err(mpsc::RecvTimeoutError::Disconnected) => return Ok(()),
            }
            continue;
        }

        match packet.read(&mut p.input) {
            Ok(()) => {
                if packet.stream() == p.v_index
                    && p.decoder.send_packet(&packet).is_ok()
                    && !p.drain(tx, ctx)?
                {
                    return Ok(());
                }
            }
            Err(_) => {
                // End of file (or unreadable): flush what the decoder still holds, then report the end.
                let _ = p.decoder.send_eof();
                if !p.drain(tx, ctx)? {
                    return Ok(());
                }
                if tx.send(Msg::Ended { serial: p.serial }).is_err() {
                    return Ok(());
                }
                ctx.request_repaint();
                at_end = true;
            }
        }
    }
}

/// For `--video-check`: confirms FFmpeg loads and can decode H.264 video and AAC sound.
/// Returns the process exit code (0 means fine).
pub fn self_check() -> i32 {
    if ffmpeg::init().is_err() {
        return 1;
    }
    let found = |id| ffmpeg::decoder::find(id).is_some();
    if found(ffmpeg::codec::Id::H264) && found(ffmpeg::codec::Id::AAC) {
        0
    } else {
        1
    }
}
