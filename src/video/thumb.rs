//! One still picture from a video, for the thumbnail panel and grid. Runs on the thumbnail
//! worker threads.

use std::path::Path;

use ffmpeg_next as ffmpeg;
use image::{DynamicImage, RgbaImage, imageops};

use super::orient;
use crate::config::{VIDEO_THUMB_MAX_PACKETS, VIDEO_THUMB_SEEK_FRACTION};

fn err<E: std::fmt::Display>(e: E) -> String {
    e.to_string()
}

/// Decodes one correctly turned frame, at most `side` pixels on its long side (never enlarged).
pub fn thumbnail(path: &Path, side: u32) -> Result<DynamicImage, String> {
    ffmpeg::init().map_err(err)?;
    let mut input = super::open_local(path).map_err(err)?;

    let (index, tag_rotation, mut decoder) = {
        let stream = input
            .streams()
            .best(ffmpeg::media::Type::Video)
            .ok_or("no video stream found")?;
        let tag_rotation = stream
            .metadata()
            .get("rotate")
            .and_then(orient::quarter_turns_from_tag);
        let codec_ctx =
            ffmpeg::codec::context::Context::from_parameters(stream.parameters()).map_err(err)?;
        let decoder = codec_ctx.decoder().video().map_err(err)?;
        (stream.index(), tag_rotation, decoder)
    };
    // A smoothing pass that is hardly visible at thumbnail size, and costs decoding time.
    decoder.skip_loop_filter(ffmpeg::Discard::All);

    // Skip a little way in, because many videos start on a black frame. The seek lands on the
    // keyframe at or before this point, so only one frame has to be decoded.
    let ts = (input.duration().max(0) as f64 * VIDEO_THUMB_SEEK_FRACTION) as i64;
    if ts > 0 {
        let _ = input.seek(ts, ..ts); // if it can't seek, use the first frame
    }

    let mut frame = ffmpeg::frame::Video::empty();
    let mut packet = ffmpeg::Packet::empty();
    let mut found = false;
    for _ in 0..VIDEO_THUMB_MAX_PACKETS {
        if packet.read(&mut input).is_err() {
            // End of file: ask the decoder for anything it is still holding.
            let _ = decoder.send_eof();
            found = decoder.receive_frame(&mut frame).is_ok();
            break;
        }
        if packet.stream() == index
            && decoder.send_packet(&packet).is_ok()
            && decoder.receive_frame(&mut frame).is_ok()
        {
            found = true;
            break;
        }
    }
    if !found {
        return Err("no picture could be decoded".to_string());
    }

    let turns = frame
        .side_data(ffmpeg::frame::side_data::Type::DisplayMatrix)
        .and_then(|sd| orient::matrix_from_bytes(sd.data()))
        .and_then(orient::quarter_turns_from_matrix)
        .or(tag_rotation)
        .unwrap_or(0);

    let (sw, sh) = (frame.width(), frame.height());
    if sw == 0 || sh == 0 {
        return Err("empty video frame".to_string());
    }
    let scale = (side as f64 / sw.max(sh) as f64).min(1.0);
    let dw = ((sw as f64 * scale).round() as u32).max(2);
    let dh = ((sh as f64 * scale).round() as u32).max(2);

    let mut scaler = ffmpeg::software::scaling::Context::get(
        frame.format(),
        sw,
        sh,
        ffmpeg::format::Pixel::RGBA,
        dw,
        dh,
        ffmpeg::software::scaling::flag::Flags::FAST_BILINEAR,
    )
    .map_err(err)?;
    let mut rgba = ffmpeg::frame::Video::empty();
    scaler.run(&frame, &mut rgba).map_err(err)?;

    // Rows may be padded, so copy only the visible part of each one.
    let stride = rgba.stride(0);
    let row_len = dw as usize * 4;
    let data = rgba.data(0);
    let mut buf = Vec::with_capacity(row_len * dh as usize);
    for row in 0..dh as usize {
        let start = row * stride;
        buf.extend_from_slice(&data[start..start + row_len]);
    }
    let img = RgbaImage::from_raw(dw, dh, buf).ok_or("bad frame size")?;

    let img = match turns % 4 {
        1 => imageops::rotate90(&img),
        2 => imageops::rotate180(&img),
        3 => imageops::rotate270(&img),
        _ => img,
    };
    Ok(DynamicImage::ImageRgba8(img))
}
