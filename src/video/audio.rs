//! Sound for the embedded player (only built with the `video` feature).
//!
//! One background thread per video opens the file a second time, decodes just the audio track,
//! converts it to what the sound card wants (see `pcm.rs`) and hands it over in small chunks.
//! The sound card's own callback plays the chunks. That thread also owns the card's stream, so
//! opening the device never stalls the window.
//!
//! The sound is the master clock: the callback records which moment of the video is being heard,
//! and the player pulls the picture's clock back whenever the two drift apart. A video with no
//! audio track, no sound card, or a card that fails simply plays silently as before.

use std::path::Path;
use std::sync::Arc;
use std::sync::atomic::{AtomicBool, AtomicU8, AtomicU32, AtomicU64, Ordering};
use std::sync::mpsc::{self, Receiver, Sender, SyncSender, TrySendError};
use std::thread;
use std::time::Duration;

use cpal::traits::{DeviceTrait, HostTrait, StreamTrait};
use cpal::{FromSample, Sample, SizedSample};
use ffmpeg_next as ffmpeg;

use super::pcm::{self, Resampler, SampleKind};
use crate::config::{AUDIO_QUEUE_CHUNKS, AUDIO_SYNC_OFFSET_SECS};

// ---------------------------------------------------------------------------------------------
// Volume and mute (shared by every video, so they carry over from one to the next)
// ---------------------------------------------------------------------------------------------

pub use super::loudness::{muted, set_muted, set_volume, volume};

/// The volume you actually hear: zero while muted.
pub fn effective_volume() -> f32 {
    if muted() { 0.0 } else { volume() }
}

pub fn toggle_mute() {
    let (volume, muted) = pcm::toggled_mute(volume(), muted());
    set_volume(volume);
    set_muted(muted);
}

// ---------------------------------------------------------------------------------------------
// State shared between the player (UI thread), the audio thread and the sound card's callback
// ---------------------------------------------------------------------------------------------

const STATE_STARTING: u8 = 0;
const STATE_READY: u8 = 1;
/// No audio track, no sound card, or the card failed: the video plays without sound.
const STATE_NONE: u8 = 2;

pub struct AudioShared {
    state: AtomicU8,
    /// While true the callback plays silence and keeps its place.
    paused: AtomicBool,
    /// Which seek the callback is playing for; chunks from before the latest seek are dropped.
    serial: AtomicU32,
    /// True while sound is actually coming out, so `position_us` can be trusted.
    valid: AtomicBool,
    /// The moment of the video being heard, in microseconds.
    position_us: AtomicU64,
}

impl AudioShared {
    /// Starts paused: sound is held back until the first picture is ready.
    pub fn new() -> Self {
        AudioShared {
            state: AtomicU8::new(STATE_STARTING),
            paused: AtomicBool::new(true),
            serial: AtomicU32::new(0),
            valid: AtomicBool::new(false),
            position_us: AtomicU64::new(0),
        }
    }

    /// True once the sound card is playing this video's audio (so volume controls make sense).
    pub fn is_ready(&self) -> bool {
        self.state.load(Ordering::Relaxed) == STATE_READY
    }

    /// True while the audio thread is still finding out whether there is sound and opening the card.
    pub fn is_starting(&self) -> bool {
        self.state.load(Ordering::Relaxed) == STATE_STARTING
    }

    pub fn set_paused(&self, paused: bool) {
        self.paused.store(paused, Ordering::Relaxed);
    }

    /// Call before sending a seek to the audio thread.
    pub fn begin_seek(&self, serial: u32) {
        self.serial.store(serial, Ordering::Relaxed);
        self.valid.store(false, Ordering::Relaxed);
    }

    /// The moment of the video being heard right now, in seconds, if there is sound playing.
    pub fn position(&self) -> Option<f64> {
        let playing = self.is_ready()
            && self.valid.load(Ordering::Relaxed)
            && !self.paused.load(Ordering::Relaxed);
        playing.then(|| self.position_us.load(Ordering::Relaxed) as f64 / 1_000_000.0)
    }
}

pub enum Cmd {
    Seek { target: f64, serial: u32 },
}

/// A piece of sound ready for the sound card.
struct Chunk {
    serial: u32,
    /// Media time of the first frame, in seconds.
    pts: f64,
    /// Interleaved floats in the sound card's channel count and sample rate.
    samples: Vec<f32>,
}

fn err<E: std::fmt::Display>(e: E) -> String {
    e.to_string()
}

/// Starts the audio thread for `path`. Returns the channel for sending it seeks.
pub fn spawn(path: &Path, shared: Arc<AudioShared>, stop: Arc<AtomicBool>) -> Sender<Cmd> {
    let (cmd_tx, cmd_rx) = mpsc::channel();
    let path = path.to_path_buf();
    thread::spawn(move || {
        // Whatever goes wrong (no track, no device, a broken stream), the video just plays silently.
        let _ = audio_loop(&path, &shared, &cmd_rx, &stop);
        shared.state.store(STATE_NONE, Ordering::Relaxed);
    });
    cmd_tx
}

// ---------------------------------------------------------------------------------------------
// The sound card side
// ---------------------------------------------------------------------------------------------

struct Output {
    rate: u32,
    channels: usize,
}

/// Plays queued chunks. Runs on the sound card's own thread, so it never waits or allocates.
struct Mixer {
    rx: Receiver<Chunk>,
    shared: Arc<AudioShared>,
    rate: f64,
    channels: usize,
    cur: Vec<f32>,
    offset: usize,
    cur_pts: f64,
    cur_serial: u32,
}

impl Mixer {
    fn fill<T: Sample + FromSample<f32>>(&mut self, out: &mut [T], latency: f64) {
        if self.shared.paused.load(Ordering::Relaxed) {
            out.fill(T::EQUILIBRIUM);
            return;
        }
        let serial = self.shared.serial.load(Ordering::Relaxed);
        if self.cur_serial != serial {
            self.cur.clear(); // left over from before a seek
            self.offset = 0;
            self.cur_serial = serial;
        }
        let gain = pcm::gain_for(volume(), muted());

        let mut written = 0;
        let mut first_time: Option<f64> = None;
        while written < out.len() {
            if self.offset >= self.cur.len() {
                match self.rx.try_recv() {
                    Ok(chunk) if chunk.serial == serial => {
                        self.cur = chunk.samples;
                        self.offset = 0;
                        self.cur_pts = chunk.pts;
                    }
                    Ok(_) => continue, // an old chunk from before a seek
                    Err(_) => break,   // nothing ready yet
                }
            }
            let n = (out.len() - written).min(self.cur.len() - self.offset);
            if first_time.is_none() {
                let frame = (self.offset / self.channels) as f64;
                first_time = Some(self.cur_pts + frame / self.rate);
            }
            let source = &self.cur[self.offset..self.offset + n];
            for (dst, src) in out[written..written + n].iter_mut().zip(source) {
                *dst = T::from_sample((*src * gain).clamp(-1.0, 1.0));
            }
            written += n;
            self.offset += n;
        }
        out[written..].fill(T::EQUILIBRIUM);

        match first_time {
            Some(t) => {
                // The sound just written is heard `latency` from now.
                let heard = (t - latency - AUDIO_SYNC_OFFSET_SECS).max(0.0);
                self.shared
                    .position_us
                    .store((heard * 1_000_000.0) as u64, Ordering::Relaxed);
                self.shared.valid.store(true, Ordering::Relaxed);
            }
            // Starved: let the picture run on its own clock until sound is flowing again.
            None => self.shared.valid.store(false, Ordering::Relaxed),
        }
    }
}

fn rate_of(rate: cpal::SampleRate) -> u32 {
    rate.0
}

fn sample_rate_from_hz(hz: u32) -> cpal::SampleRate {
    cpal::SampleRate(hz)
}

fn sample_rate_hz(config: &cpal::SupportedStreamConfig) -> u32 {
    rate_of(config.sample_rate())
}

fn is_playable(format: cpal::SampleFormat) -> bool {
    matches!(
        format,
        cpal::SampleFormat::F32
            | cpal::SampleFormat::I16
            | cpal::SampleFormat::U16
            | cpal::SampleFormat::I32
    )
}

/// The card's default setup, except that it is opened at the file's own sample rate when the
/// card allows it, so nothing has to be resampled.
fn choose_config(
    device: &cpal::Device,
    wanted_rate: u32,
) -> Result<cpal::SupportedStreamConfig, String> {
    let default = device.default_output_config().map_err(err)?;
    let default_rate = sample_rate_hz(&default);
    let channels = default.channels();
    let same_kind = |c: &cpal::SupportedStreamConfigRange| {
        c.channels() == channels && is_playable(c.sample_format())
    };

    let ranges: Vec<(u32, u32)> = device
        .supported_output_configs()
        .map(|configs| {
            configs
                .filter(|c| same_kind(c))
                .map(|c| (rate_of(c.min_sample_rate()), rate_of(c.max_sample_rate())))
                .collect()
        })
        .unwrap_or_default();

    let rate = pcm::choose_rate(wanted_rate, default_rate, &ranges);
    if rate == default_rate {
        return Ok(default);
    }
    let better = device
        .supported_output_configs()
        .ok()
        .and_then(|mut configs| {
            configs.find_map(|c| {
                if same_kind(&c) {
                    c.try_with_sample_rate(sample_rate_from_hz(rate))
                } else {
                    None
                }
            })
        });
    Ok(better.unwrap_or(default))
}

fn build_stream<T>(
    device: &cpal::Device,
    config: &cpal::StreamConfig,
    mut mixer: Mixer,
    on_error: impl FnMut(cpal::StreamError) + Send + 'static,
) -> Result<cpal::Stream, String>
where
    T: SizedSample + FromSample<f32> + Send + 'static,
{
    device
        .build_output_stream(
            config,
            move |data: &mut [T], info: &cpal::OutputCallbackInfo| {
                let time = info.timestamp();
                let latency = time
                    .playback
                    .duration_since(&time.callback)
                    .map(|d| d.as_secs_f64())
                    .unwrap_or(0.0);
                mixer.fill(data, latency);
            },
            on_error,
            None,
        )
        .map_err(err)
}

/// Opens the default sound card and starts its stream, fed from `rx`.
fn start_output(
    shared: &Arc<AudioShared>,
    rx: Receiver<Chunk>,
    wanted_rate: u32,
) -> Result<(cpal::Stream, Output), String> {
    let device = cpal::default_host()
        .default_output_device()
        .ok_or("no sound output device")?;
    let supported = choose_config(&device, wanted_rate)?;
    let output = Output {
        rate: sample_rate_hz(&supported),
        channels: usize::from(supported.channels()),
    };
    let config = supported.config();

    let mixer = Mixer {
        rx,
        shared: Arc::clone(shared),
        rate: f64::from(output.rate),
        channels: output.channels.max(1),
        cur: Vec::new(),
        offset: 0,
        cur_pts: 0.0,
        cur_serial: 0,
    };
    let failed = Arc::clone(shared);
    let on_error = move |_: cpal::StreamError| failed.state.store(STATE_NONE, Ordering::Relaxed);

    let stream = match supported.sample_format() {
        cpal::SampleFormat::F32 => build_stream::<f32>(&device, &config, mixer, on_error),
        cpal::SampleFormat::I16 => build_stream::<i16>(&device, &config, mixer, on_error),
        cpal::SampleFormat::U16 => build_stream::<u16>(&device, &config, mixer, on_error),
        cpal::SampleFormat::I32 => build_stream::<i32>(&device, &config, mixer, on_error),
        other => Err(format!("unsupported sound card format {other:?}")),
    }?;
    stream.play().map_err(err)?;
    Ok((stream, output))
}

// ---------------------------------------------------------------------------------------------
// The decoding side
// ---------------------------------------------------------------------------------------------

/// How an FFmpeg sample format is laid out: its kind, and whether each channel has its own plane.
fn sample_layout(format: ffmpeg::format::Sample) -> Option<(SampleKind, bool)> {
    use ffmpeg::format::Sample;
    use ffmpeg::format::sample::Type;
    let planar = |t: Type| matches!(t, Type::Planar);
    Some(match format {
        Sample::None => return None,
        Sample::U8(t) => (SampleKind::U8, planar(t)),
        Sample::I16(t) => (SampleKind::I16, planar(t)),
        Sample::I32(t) => (SampleKind::I32, planar(t)),
        Sample::I64(t) => (SampleKind::I64, planar(t)),
        Sample::F32(t) => (SampleKind::F32, planar(t)),
        Sample::F64(t) => (SampleKind::F64, planar(t)),
        // Newer FFmpeg versions add formats we can't play (such as DSD); older ones have none left over.
        #[allow(unreachable_patterns)]
        _ => return None,
    })
}

/// Turns decoded frames into the sound card's channel count and sample rate.
struct Converter {
    out_rate: u32,
    out_channels: usize,
    resampler: Option<Resampler>,
}

impl Converter {
    fn reset(&mut self) {
        if let Some(r) = &mut self.resampler {
            r.reset();
        }
    }

    fn convert(&mut self, frame: &ffmpeg::frame::Audio) -> Option<Vec<f32>> {
        let (kind, planar) = sample_layout(frame.format())?;
        let channels = usize::from(frame.channels());
        let rate = frame.rate();
        let planes: Vec<&[u8]> = (0..frame.planes()).map(|i| frame.data(i)).collect();
        let raw = pcm::to_interleaved_f32(kind, planar, channels, frame.samples(), &planes)?;
        let mapped = pcm::remap_channels(&raw, channels, self.out_channels);

        if self.resampler.as_ref().is_none_or(|r| r.in_rate() != rate) {
            self.resampler = Some(Resampler::new(rate, self.out_rate, self.out_channels));
        }
        let resampler = self.resampler.as_mut()?;
        let mut out = Vec::with_capacity(mapped.len() * 2);
        resampler.process(&mapped, &mut out);
        Some(out)
    }
}

enum Flow {
    Go,
    /// A seek arrived while waiting to hand over a chunk; go and handle it.
    Interrupted,
    Stop,
}

struct Feeder<'a> {
    tx: SyncSender<Chunk>,
    stop: &'a AtomicBool,
    cmd_rx: &'a Receiver<Cmd>,
    /// A command read while waiting for room in the queue; handled at the top of the main loop.
    pending: Option<Cmd>,
    conv: Converter,
    time_base: f64,
    serial: u32,
    /// After a seek, sound before this time is decoded but not played.
    skip_until: Option<f64>,
    /// Where the next frame starts if it carries no timestamp.
    next_pts: f64,
    frame: ffmpeg::frame::Audio,
}

impl Feeder<'_> {
    /// Hands over one chunk, waiting for room in the queue (and giving up for a seek or a stop).
    fn push(&mut self, mut chunk: Chunk) -> Flow {
        loop {
            match self.tx.try_send(chunk) {
                Ok(()) => return Flow::Go,
                Err(TrySendError::Full(c)) => {
                    chunk = c;
                    if self.stop.load(Ordering::Relaxed) {
                        return Flow::Stop;
                    }
                    if let Ok(cmd) = self.cmd_rx.try_recv() {
                        self.pending = Some(cmd);
                        return Flow::Interrupted;
                    }
                    thread::sleep(Duration::from_millis(5));
                }
                Err(TrySendError::Disconnected(_)) => return Flow::Stop,
            }
        }
    }

    /// Converts and queues every frame the decoder currently has.
    fn drain(&mut self, decoder: &mut ffmpeg::decoder::Audio) -> Flow {
        while decoder.receive_frame(&mut self.frame).is_ok() {
            let pts = self
                .frame
                .timestamp()
                .or(self.frame.pts())
                .map(|t| t as f64 * self.time_base)
                .unwrap_or(self.next_pts);
            let in_rate = f64::from(self.frame.rate().max(1));
            self.next_pts = pts + self.frame.samples() as f64 / in_rate;

            let Some(samples) = self.conv.convert(&self.frame) else {
                continue;
            };
            let (pts, samples) = match self.skip_until {
                Some(target) => {
                    match pcm::trim_before(
                        samples,
                        self.conv.out_channels,
                        self.conv.out_rate,
                        pts,
                        target,
                    ) {
                        Some(kept) => {
                            self.skip_until = None;
                            kept
                        }
                        None => continue, // all of it is before the seek target
                    }
                }
                None => (pts, samples),
            };
            let chunk = Chunk {
                serial: self.serial,
                pts,
                samples,
            };
            match self.push(chunk) {
                Flow::Go => {}
                other => return other,
            }
        }
        Flow::Go
    }
}

fn audio_loop(
    path: &Path,
    shared: &Arc<AudioShared>,
    cmd_rx: &Receiver<Cmd>,
    stop: &AtomicBool,
) -> Result<(), String> {
    ffmpeg::init().map_err(err)?;
    let mut input = super::open_local(path).map_err(err)?;

    let (a_index, time_base, mut decoder) = {
        let stream = input
            .streams()
            .best(ffmpeg::media::Type::Audio)
            .ok_or("no audio track")?;
        let tb = stream.time_base();
        let codec_ctx =
            ffmpeg::codec::context::Context::from_parameters(stream.parameters()).map_err(err)?;
        let mut opener = codec_ctx.decoder();
        // Lets the decoder correct timestamps for the silent padding at the ends of AAC audio.
        opener.set_packet_time_base(tb);
        let decoder = opener.audio().map_err(err)?;
        (
            stream.index(),
            tb.numerator() as f64 / tb.denominator().max(1) as f64,
            decoder,
        )
    };

    let (tx, rx) = mpsc::sync_channel::<Chunk>(AUDIO_QUEUE_CHUNKS);
    // The stream stops playing when it is dropped, so it must live as long as this function.
    let (_stream, output) = start_output(shared, rx, decoder.rate())?;
    shared.state.store(STATE_READY, Ordering::Relaxed);

    let mut feeder = Feeder {
        tx,
        stop,
        cmd_rx,
        pending: None,
        conv: Converter {
            out_rate: output.rate,
            out_channels: output.channels.max(1),
            resampler: None,
        },
        time_base,
        serial: 0,
        skip_until: None,
        next_pts: 0.0,
        frame: ffmpeg::frame::Audio::empty(),
    };
    let mut packet = ffmpeg::Packet::empty();
    let mut at_end = false;

    loop {
        if stop.load(Ordering::Relaxed) {
            return Ok(());
        }

        // Newest command wins.
        let mut cmd = feeder.pending.take();
        while let Ok(c) = cmd_rx.try_recv() {
            cmd = Some(c);
        }
        if let Some(Cmd::Seek { target, serial }) = cmd {
            let ts = (target * 1_000_000.0) as i64;
            let _ = input.seek(ts, ..ts); // if the file can't seek, just keep going
            decoder.flush();
            feeder.conv.reset();
            feeder.serial = serial;
            feeder.skip_until = Some(target);
            feeder.next_pts = target;
            at_end = false;
        }

        if at_end {
            // Finished: wait for a seek (replay) or for the player to close.
            match cmd_rx.recv_timeout(Duration::from_millis(100)) {
                Ok(c) => feeder.pending = Some(c),
                Err(mpsc::RecvTimeoutError::Timeout) => {}
                Err(mpsc::RecvTimeoutError::Disconnected) => return Ok(()),
            }
            continue;
        }

        match packet.read(&mut input) {
            Ok(()) => {
                if packet.stream() == a_index && decoder.send_packet(&packet).is_ok() {
                    match feeder.drain(&mut decoder) {
                        Flow::Go => {}
                        Flow::Interrupted => continue,
                        Flow::Stop => return Ok(()),
                    }
                }
            }
            Err(_) => {
                // End of file: flush what the decoder still holds, then wait.
                let _ = decoder.send_eof();
                match feeder.drain(&mut decoder) {
                    Flow::Go => at_end = true,
                    Flow::Interrupted => continue,
                    Flow::Stop => return Ok(()),
                }
            }
        }
    }
}
