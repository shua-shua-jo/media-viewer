//! Sound maths with no FFmpeg or sound-card code in it, so it compiles and is tested in every
//! build, even though only the `video` build uses it.
//!
//! All sound here is "interleaved floats": one number between -1.0 and 1.0 per channel, frame
//! after frame (`L R L R ...` for stereo).

/// How one sample is stored in a decoded audio frame.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum SampleKind {
    U8,
    I16,
    I32,
    I64,
    F32,
    F64,
}

impl SampleKind {
    /// Bytes per sample.
    pub fn bytes(self) -> usize {
        match self {
            SampleKind::U8 => 1,
            SampleKind::I16 => 2,
            SampleKind::I32 | SampleKind::F32 => 4,
            SampleKind::I64 | SampleKind::F64 => 8,
        }
    }

    /// Reads one sample (native byte order) as a number between -1.0 and 1.0.
    /// `b` must hold exactly `self.bytes()` bytes.
    fn read(self, b: &[u8]) -> f32 {
        let value = match self {
            SampleKind::U8 => (f32::from(b[0]) - 128.0) / 128.0,
            SampleKind::I16 => f32::from(i16::from_ne_bytes([b[0], b[1]])) / 32768.0,
            SampleKind::I32 => {
                (f64::from(i32::from_ne_bytes([b[0], b[1], b[2], b[3]])) / 2_147_483_648.0) as f32
            }
            SampleKind::I64 => {
                let v = i64::from_ne_bytes([b[0], b[1], b[2], b[3], b[4], b[5], b[6], b[7]]);
                (v as f64 / (1u64 << 63) as f64) as f32
            }
            SampleKind::F32 => f32::from_ne_bytes([b[0], b[1], b[2], b[3]]),
            SampleKind::F64 => {
                f64::from_ne_bytes([b[0], b[1], b[2], b[3], b[4], b[5], b[6], b[7]]) as f32
            }
        };
        // Damaged files can produce NaN or infinity; never let those reach the speakers.
        if value.is_finite() { value } else { 0.0 }
    }
}

/// Converts one decoded audio frame to interleaved floats. `planes` are the frame's data planes:
/// one plane holding every channel if the frame is packed, or one plane per channel if `planar`.
/// Returns `None` if the planes are too short for `frames` samples.
pub fn to_interleaved_f32(
    kind: SampleKind,
    planar: bool,
    channels: usize,
    frames: usize,
    planes: &[&[u8]],
) -> Option<Vec<f32>> {
    if channels == 0 {
        return None;
    }
    let bytes = kind.bytes();
    let mut out = vec![0.0f32; frames * channels];
    if planar {
        if planes.len() < channels {
            return None;
        }
        for (c, plane) in planes.iter().take(channels).enumerate() {
            if plane.len() < frames * bytes {
                return None;
            }
            for f in 0..frames {
                out[f * channels + c] = kind.read(&plane[f * bytes..(f + 1) * bytes]);
            }
        }
    } else {
        let plane = planes.first()?;
        if plane.len() < frames * channels * bytes {
            return None;
        }
        for (i, slot) in out.iter_mut().enumerate() {
            *slot = kind.read(&plane[i * bytes..(i + 1) * bytes]);
        }
    }
    Some(out)
}

/// Folds a surround frame (front left, front right, centre, LFE, back left, back right, ...) down
/// to left and right, scaled so a steady signal stays at the same level.
fn downmix(frame: &[f32]) -> (f32, f32) {
    const SIDE: f32 = 0.707;
    let centre = frame[2] * SIDE;
    let (back_l, back_r, norm) = if frame.len() >= 6 {
        (frame[4] * SIDE, frame[5] * SIDE, 1.0 + 2.0 * SIDE)
    } else {
        (0.0, 0.0, 1.0 + SIDE)
    };
    (
        (frame[0] + centre + back_l) / norm,
        (frame[1] + centre + back_r) / norm,
    )
}

/// Changes interleaved `input` from `src` channels to `dst` channels: mono is copied to both
/// sides, surround is folded down to stereo, stereo is averaged for mono, and extra output
/// channels stay silent.
pub fn remap_channels(input: &[f32], src: usize, dst: usize) -> Vec<f32> {
    if src == 0 || dst == 0 {
        return Vec::new();
    }
    if src == dst {
        return input.to_vec();
    }
    let mut out = Vec::with_capacity(input.len() / src * dst);
    for frame in input.chunks_exact(src) {
        let (l, r) = match src {
            1 => (frame[0], frame[0]),
            2 => (frame[0], frame[1]),
            _ => downmix(frame),
        };
        match dst {
            1 => out.push((l + r) / 2.0),
            _ => {
                out.push(l);
                out.push(r);
                out.extend(std::iter::repeat_n(0.0, dst - 2));
            }
        }
    }
    out
}

/// Converts interleaved sound from one sample rate to another by linear interpolation.
/// It keeps its place between calls, so a stream can be fed in pieces of any size.
pub struct Resampler {
    in_rate: u32,
    channels: usize,
    /// Input frames to advance per output frame.
    step: f64,
    /// Position of the next output frame, counted from the last input frame of the previous piece
    /// (which is position 0; the first frame of the current piece is position 1).
    pos: f64,
    /// The last input frame of the previous piece.
    last: Vec<f32>,
    identity: bool,
}

impl Resampler {
    pub fn new(in_rate: u32, out_rate: u32, channels: usize) -> Self {
        let channels = channels.max(1);
        let (in_rate, out_rate) = (in_rate.max(1), out_rate.max(1));
        Resampler {
            in_rate,
            channels,
            step: f64::from(in_rate) / f64::from(out_rate),
            pos: 1.0,
            last: vec![0.0; channels],
            identity: in_rate == out_rate,
        }
    }

    pub fn in_rate(&self) -> u32 {
        self.in_rate
    }

    /// Forgets the previous piece (after a seek).
    pub fn reset(&mut self) {
        self.pos = 1.0;
        self.last.fill(0.0);
    }

    /// Appends the converted `input` to `out`. A frame or so at the end of `input` is held back
    /// until the next call, because the output needs the frame after it.
    pub fn process(&mut self, input: &[f32], out: &mut Vec<f32>) {
        if self.identity {
            out.extend_from_slice(input);
            return;
        }
        let ch = self.channels;
        let frames = input.len() / ch;
        if frames == 0 {
            return;
        }
        // Frame 0 is the held-back one from last time; frames 1..=frames are this piece's.
        let at = |i: usize, c: usize| -> f32 {
            if i == 0 {
                self.last[c]
            } else {
                input[(i - 1) * ch + c]
            }
        };
        let mut pos = self.pos;
        loop {
            let i = pos.floor() as usize;
            if i >= frames {
                break;
            }
            let frac = (pos - i as f64) as f32;
            for c in 0..ch {
                let (a, b) = (at(i, c), at(i + 1, c));
                out.push(a + (b - a) * frac);
            }
            pos += self.step;
        }
        self.pos = pos - frames as f64;
        self.last
            .copy_from_slice(&input[(frames - 1) * ch..frames * ch]);
    }
}

/// How many frames at the start of a chunk that begins at `pts` lie before `target` (seconds).
pub fn frames_before(pts: f64, target: f64, rate: u32) -> usize {
    if pts >= target {
        0
    } else {
        ((target - pts) * f64::from(rate)).round() as usize
    }
}

/// After a seek: cuts the part of an interleaved chunk (starting at `pts`) that lies before
/// `target`. Returns the new start time and the samples, or `None` if nothing is left.
pub fn trim_before(
    mut samples: Vec<f32>,
    channels: usize,
    rate: u32,
    pts: f64,
    target: f64,
) -> Option<(f64, Vec<f32>)> {
    let channels = channels.max(1);
    let total = samples.len() / channels;
    let skip = frames_before(pts, target, rate);
    if skip >= total {
        return None;
    }
    if skip == 0 {
        return Some((pts, samples));
    }
    samples.drain(..skip * channels);
    Some((pts + skip as f64 / f64::from(rate), samples))
}

/// The multiplier for the speakers, from the volume slider (0.0 to 1.0). Squaring the slider
/// makes the quiet half of it more useful, as people hear loudness on a curve.
pub fn gain_for(volume: f32, muted: bool) -> f32 {
    if muted {
        0.0
    } else {
        let v = volume.clamp(0.0, 1.0);
        v * v
    }
}

/// What the mute button does. If the sound is off (muted, or the slider is at zero) it comes back
/// on, at a middle level if the slider had been left near zero; otherwise it is muted.
/// Returns the new `(volume, muted)`.
pub fn toggled_mute(volume: f32, muted: bool) -> (f32, bool) {
    if muted || volume <= 0.0 {
        let restored = if volume < 0.05 { 0.5 } else { volume };
        (restored, false)
    } else {
        (volume, true)
    }
}

/// Picks the sample rate to open the sound card at. The file's own rate (`wanted`) is best,
/// because then nothing has to be resampled; if none of the card's `(min, max)` ranges covers it,
/// the card's default is used.
pub fn choose_rate(wanted: u32, default: u32, supported: &[(u32, u32)]) -> u32 {
    if wanted > 0
        && supported
            .iter()
            .any(|&(lo, hi)| (lo..=hi).contains(&wanted))
    {
        wanted
    } else {
        default
    }
}

/// Audio is the master clock. If the picture's clock has drifted more than `threshold` seconds
/// from the sound's, returns the time the picture should jump to; otherwise `None`.
pub fn resync_target(video_now: f64, audio_now: f64, threshold: f64) -> Option<f64> {
    if (audio_now - video_now).abs() > threshold {
        Some(audio_now)
    } else {
        None
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn i16_bytes(values: &[i16]) -> Vec<u8> {
        values.iter().flat_map(|v| v.to_ne_bytes()).collect()
    }

    fn f32_bytes(values: &[f32]) -> Vec<u8> {
        values.iter().flat_map(|v| v.to_ne_bytes()).collect()
    }

    fn close(a: f32, b: f32) -> bool {
        (a - b).abs() < 1e-4
    }

    // ---- sample conversion ----

    #[test]
    fn each_sample_kind_maps_to_minus_one_to_one() {
        let read = |kind: SampleKind, bytes: &[u8]| kind.read(bytes);
        assert!(close(read(SampleKind::U8, &[128]), 0.0));
        assert!(close(read(SampleKind::U8, &[0]), -1.0));
        assert!(read(SampleKind::U8, &[255]) > 0.99);
        assert!(close(read(SampleKind::I16, &i16::MIN.to_ne_bytes()), -1.0));
        assert!(close(read(SampleKind::I16, &16384i16.to_ne_bytes()), 0.5));
        assert!(close(
            read(SampleKind::I32, &(i32::MIN).to_ne_bytes()),
            -1.0
        ));
        assert!(close(
            read(SampleKind::I64, &(i64::MIN).to_ne_bytes()),
            -1.0
        ));
        assert!(close(read(SampleKind::F32, &0.25f32.to_ne_bytes()), 0.25));
        assert!(close(read(SampleKind::F64, &(-0.5f64).to_ne_bytes()), -0.5));
    }

    #[test]
    fn broken_float_samples_become_silence() {
        assert_eq!(SampleKind::F32.read(&f32::NAN.to_ne_bytes()), 0.0);
        assert_eq!(SampleKind::F32.read(&f32::INFINITY.to_ne_bytes()), 0.0);
        assert_eq!(SampleKind::F64.read(&f64::NAN.to_ne_bytes()), 0.0);
    }

    #[test]
    fn packed_and_planar_frames_give_the_same_result() {
        let left = [1000i16, 2000, 3000];
        let right = [-1000i16, -2000, -3000];
        let packed = i16_bytes(&[1000, -1000, 2000, -2000, 3000, -3000]);
        let (pl, pr) = (i16_bytes(&left), i16_bytes(&right));

        let a = to_interleaved_f32(SampleKind::I16, false, 2, 3, &[&packed]).unwrap();
        let b = to_interleaved_f32(SampleKind::I16, true, 2, 3, &[&pl, &pr]).unwrap();
        assert_eq!(a, b);
        assert_eq!(a.len(), 6);
        assert!(a[0] > 0.0 && a[1] < 0.0);
    }

    #[test]
    fn planes_longer_than_needed_are_fine_and_shorter_ones_are_rejected() {
        let padded = f32_bytes(&[0.1, 0.2, 0.3, 0.4, 0.5]); // five samples, only three used
        let out = to_interleaved_f32(SampleKind::F32, false, 1, 3, &[&padded]).unwrap();
        assert_eq!(out.len(), 3);

        let short = f32_bytes(&[0.1, 0.2]);
        assert!(to_interleaved_f32(SampleKind::F32, false, 1, 3, &[&short]).is_none());
        assert!(to_interleaved_f32(SampleKind::F32, true, 2, 1, &[&short]).is_none()); // one plane missing
        assert!(to_interleaved_f32(SampleKind::F32, false, 0, 1, &[&short]).is_none());
        assert!(to_interleaved_f32(SampleKind::F32, false, 1, 1, &[]).is_none());
    }

    // ---- channels ----

    #[test]
    fn mono_is_copied_to_both_sides_and_stereo_is_averaged_for_mono() {
        assert_eq!(
            remap_channels(&[0.5, -0.25], 1, 2),
            [0.5, 0.5, -0.25, -0.25]
        );
        assert_eq!(remap_channels(&[0.5, 0.1, -0.5, -0.1], 2, 1), [0.3, -0.3]);
    }

    #[test]
    fn matching_channel_counts_pass_through() {
        let stereo = [0.1, 0.2, 0.3, 0.4];
        assert_eq!(remap_channels(&stereo, 2, 2), stereo);
    }

    #[test]
    fn surround_folds_down_without_getting_louder() {
        // A steady signal on all six channels of a 5.1 frame stays at the same level in stereo.
        let frame = [0.5; 6];
        let out = remap_channels(&frame, 6, 2);
        assert_eq!(out.len(), 2);
        assert!(close(out[0], 0.5) && close(out[1], 0.5));
    }

    #[test]
    fn extra_output_channels_stay_silent() {
        assert_eq!(remap_channels(&[0.5, -0.5], 2, 4), [0.5, -0.5, 0.0, 0.0]);
        assert!(remap_channels(&[0.5], 0, 2).is_empty());
        assert!(remap_channels(&[0.5], 1, 0).is_empty());
    }

    // ---- resampling ----

    #[test]
    fn equal_rates_pass_through_untouched() {
        let mut r = Resampler::new(48000, 48000, 2);
        let input = [0.1, 0.2, 0.3, 0.4];
        let mut out = Vec::new();
        r.process(&input, &mut out);
        assert_eq!(out, input);
    }

    #[test]
    fn doubling_the_rate_interpolates_between_samples() {
        let mut r = Resampler::new(24000, 48000, 1);
        let mut out = Vec::new();
        r.process(&[0.0, 1.0, 2.0, 3.0], &mut out);
        assert_eq!(out, [0.0, 0.5, 1.0, 1.5, 2.0, 2.5]);
    }

    #[test]
    fn output_length_follows_the_rate_ratio() {
        let input = vec![0.0f32; 1000];
        let mut out = Vec::new();
        Resampler::new(44100, 48000, 1).process(&input, &mut out);
        assert!((out.len() as i64 - 1088).abs() <= 2, "got {}", out.len());

        let mut out = Vec::new();
        Resampler::new(48000, 24000, 1).process(&input, &mut out);
        assert!((out.len() as i64 - 500).abs() <= 2, "got {}", out.len());
    }

    #[test]
    fn a_steady_signal_stays_steady() {
        let mut out = Vec::new();
        Resampler::new(44100, 48000, 2).process(&vec![0.25f32; 2000], &mut out);
        assert!(out.iter().all(|v| close(*v, 0.25)));
    }

    #[test]
    fn feeding_in_pieces_matches_feeding_all_at_once() {
        let input: Vec<f32> = (0..1000).map(|i| (i as f32 * 0.01).sin()).collect();

        let mut whole = Vec::new();
        Resampler::new(44100, 48000, 1).process(&input, &mut whole);

        let mut pieces = Vec::new();
        let mut r = Resampler::new(44100, 48000, 1);
        r.process(&input[..333], &mut pieces);
        r.process(&input[333..], &mut pieces);

        assert!((whole.len() as i64 - pieces.len() as i64).abs() <= 1);
        for (a, b) in whole.iter().zip(&pieces) {
            assert!(close(*a, *b));
        }
    }

    #[test]
    fn reset_forgets_the_previous_piece() {
        let mut r = Resampler::new(24000, 48000, 1);
        let mut out = Vec::new();
        r.process(&[5.0, 5.0, 5.0], &mut out);
        r.reset();
        out.clear();
        r.process(&[0.0, 1.0, 2.0, 3.0], &mut out);
        assert_eq!(out, [0.0, 0.5, 1.0, 1.5, 2.0, 2.5]);
    }

    // ---- seeking and sync ----

    #[test]
    fn a_chunk_that_straddles_the_seek_target_is_cut() {
        // Stereo at 1000 Hz: 100 frames from t = 1.0 s; the seek target is 1.04 s, so 40 frames go.
        let samples = vec![0.5f32; 200];
        let (start, kept) = trim_before(samples, 2, 1000, 1.0, 1.04).unwrap();
        assert!((start - 1.04).abs() < 1e-9);
        assert_eq!(kept.len(), 120);
    }

    #[test]
    fn chunks_after_the_target_are_untouched_and_ones_before_it_vanish() {
        let samples = vec![0.5f32; 100];
        let (start, kept) = trim_before(samples.clone(), 2, 1000, 2.0, 1.0).unwrap();
        assert_eq!(start, 2.0);
        assert_eq!(kept.len(), 100);

        assert!(trim_before(samples, 2, 1000, 0.0, 5.0).is_none());
        assert!(trim_before(Vec::new(), 2, 1000, 1.0, 1.0).is_none());
    }

    #[test]
    fn volume_is_squared_and_mute_silences() {
        assert_eq!(gain_for(1.0, false), 1.0);
        assert_eq!(gain_for(0.0, false), 0.0);
        assert!(close(gain_for(0.5, false), 0.25));
        assert_eq!(gain_for(1.0, true), 0.0);
        assert_eq!(gain_for(7.0, false), 1.0); // out-of-range sliders are clamped
    }

    #[test]
    fn small_drift_is_left_alone_and_big_drift_follows_the_sound() {
        assert_eq!(resync_target(10.00, 10.03, 0.05), None);
        assert_eq!(resync_target(10.00, 9.97, 0.05), None);
        assert_eq!(resync_target(10.00, 10.20, 0.05), Some(10.20));
        assert_eq!(resync_target(10.20, 10.00, 0.05), Some(10.00));
    }

    #[test]
    fn the_mute_button_toggles_and_never_leaves_you_with_silence() {
        assert_eq!(toggled_mute(0.8, false), (0.8, true)); // mute, remembering the level
        assert_eq!(toggled_mute(0.8, true), (0.8, false)); // unmute to the same level
        assert_eq!(toggled_mute(0.0, false), (0.5, false)); // slider at zero: bring sound back
        assert_eq!(toggled_mute(0.03, true), (0.5, false));
    }

    #[test]
    fn the_files_own_rate_is_used_when_the_card_can_do_it() {
        assert_eq!(choose_rate(44100, 48000, &[(8000, 96000)]), 44100);
        assert_eq!(choose_rate(44100, 48000, &[(48000, 48000)]), 48000); // fixed-rate card
        assert_eq!(
            choose_rate(44100, 48000, &[(8000, 16000), (44100, 48000)]),
            44100
        );
        assert_eq!(choose_rate(0, 48000, &[(8000, 96000)]), 48000); // unknown file rate
        assert_eq!(choose_rate(44100, 48000, &[]), 48000); // card listed nothing
    }
}
