//! The volume and mute switch, shared by every video and remembered between runs.
//!
//! This is compiled in every build (not just `video` builds) so the settings code can read and
//! write it without caring which build it is. Without the `video` feature nothing plays sound, so
//! changing it has no audible effect.

use std::sync::atomic::{AtomicBool, AtomicU32, Ordering};

use crate::config::AUDIO_DEFAULT_VOLUME;

static VOLUME_BITS: AtomicU32 = AtomicU32::new(AUDIO_DEFAULT_VOLUME.to_bits());
static MUTED: AtomicBool = AtomicBool::new(false);

/// The slider's level, from 0.0 to 1.0 (kept even while muted).
pub fn volume() -> f32 {
    f32::from_bits(VOLUME_BITS.load(Ordering::Relaxed))
}

pub fn set_volume(volume: f32) {
    if volume.is_nan() {
        return;
    }
    VOLUME_BITS.store(volume.clamp(0.0, 1.0).to_bits(), Ordering::Relaxed);
}

pub fn muted() -> bool {
    MUTED.load(Ordering::Relaxed)
}

pub fn set_muted(muted: bool) {
    MUTED.store(muted, Ordering::Relaxed);
}
