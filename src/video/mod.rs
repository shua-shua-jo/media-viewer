//! Embedded video playback.
//!
//! With the `video` Cargo feature the real FFmpeg-based player is used. Without it, a placeholder
//! `Player` that can never be created is used, so the rest of the app compiles the same either way
//! and simply falls back to opening the system's default video player.

#[cfg(feature = "video")]
mod player;
#[cfg(feature = "video")]
pub use player::Player;

#[cfg(not(feature = "video"))]
mod stub;
#[cfg(not(feature = "video"))]
pub use stub::Player;
// Pure helpers for rotated videos. Only the `video` build uses them, but they are always tested.
#[cfg(feature = "video")]
mod audio;
#[cfg_attr(not(feature = "video"), allow(dead_code))]
mod orient;
// Sound maths (sample conversion, channels, resampling, A/V sync). Only the `video` build uses
// it, but it is always compiled and tested.
#[cfg_attr(not(feature = "video"), allow(dead_code))]
mod pcm;
// The volume and mute switch. Always compiled, so settings can remember it in any build.
mod loudness;
pub use loudness::{muted, set_muted, set_volume, volume};
