//! Instant previews: the small JPEG that cameras and phones store inside a photo's EXIF data.
//! Only the start of the file is read, and the photo itself is never decoded.

use std::fs::File;
use std::io::Read;
use std::path::Path;

use eframe::egui;
use image::ImageFormat;
use image::metadata::Orientation;

/// How much of the file is read while looking for the preview.
const READ_BYTES: u64 = 256 * 1024;

struct Found<'a> {
    jpeg: &'a [u8],
    orientation: u8,
    /// Width and height of the photo as stored, if they were within the bytes read.
    size: Option<(u16, u16)>,
}

/// The embedded preview, turned upright. An error means this file has none we can use.
pub fn decode_preview(path: &Path) -> Result<egui::ColorImage, String> {
    let mut data = Vec::new();
    File::open(path)
        .and_then(|f| f.take(READ_BYTES).read_to_end(&mut data))
        .map_err(|e| e.to_string())?;
    let found = find(&data).ok_or("no embedded preview")?;

    let mut img = image::load_from_memory_with_format(found.jpeg, ImageFormat::Jpeg)
        .map_err(|e| e.to_string())?;

    // Cameras often pad the preview with black bars; crop it to the photo's shape.
    if let Some((w, h)) = found.size {
        let (w, h) = (u64::from(w), u64::from(h));
        let (tw, th) = (u64::from(img.width()), u64::from(img.height()));
        let (cw, ch) = if tw * h > th * w {
            ((th * w / h).max(1), th)
        } else {
            (tw, (tw * h / w).max(1))
        };
        img = img.crop_imm(
            ((tw - cw) / 2) as u32,
            ((th - ch) / 2) as u32,
            cw as u32,
            ch as u32,
        );
    }
    img.apply_orientation(
        Orientation::from_exif(found.orientation).unwrap_or(Orientation::NoTransforms),
    );

    let rgba = img.to_rgba8();
    let size = [rgba.width() as usize, rgba.height() as usize];
    Ok(egui::ColorImage::from_rgba_unmultiplied(
        size,
        rgba.as_raw(),
    ))
}

/// Walks the JPEG's segments, looking for the EXIF block and the photo's size.
fn find(data: &[u8]) -> Option<Found<'_>> {
    if !data.starts_with(&[0xFF, 0xD8]) {
        return None;
    }
    let mut pos = 2;
    let mut exif = None;
    let mut size = None;
    while let Some(&[0xFF, marker]) = data.get(pos..pos + 2) {
        match marker {
            0xFF => pos += 1,
            0x01 | 0xD0..=0xD7 => pos += 2,
            0xD9 | 0xDA => break, // end of file, or the picture data starts
            _ => {
                let Some(&[a, b]) = data.get(pos + 2..pos + 4) else {
                    break;
                };
                let len = usize::from(u16::from_be_bytes([a, b]));
                if len < 2 {
                    break;
                }
                let Some(seg) = data.get(pos + 4..pos + 2 + len) else {
                    break;
                };
                if marker == 0xE1 && exif.is_none() {
                    exif = seg.strip_prefix(b"Exif\0\0");
                }
                let is_frame =
                    matches!(marker, 0xC0..=0xCF) && !matches!(marker, 0xC4 | 0xC8 | 0xCC);
                if is_frame && let Some(&[h1, h2, w1, w2]) = seg.get(1..5) {
                    let w = u16::from_be_bytes([w1, w2]);
                    let h = u16::from_be_bytes([h1, h2]);
                    if w > 0 && h > 0 {
                        size = Some((w, h));
                    }
                }
                pos += 2 + len;
            }
        }
    }
    let (jpeg, orientation) = parse_exif(exif?)?;
    Some(Found {
        jpeg,
        orientation,
        size,
    })
}

/// Returns the preview's bytes and the photo's orientation from a TIFF-structured EXIF block.
fn parse_exif(tiff: &[u8]) -> Option<(&[u8], u8)> {
    let little = match tiff.get(..2)? {
        b"II" => true,
        b"MM" => false,
        _ => return None,
    };
    let u16_at = |at: usize| -> Option<u16> {
        let b: [u8; 2] = tiff.get(at..at.checked_add(2)?)?.try_into().ok()?;
        Some(if little {
            u16::from_le_bytes(b)
        } else {
            u16::from_be_bytes(b)
        })
    };
    let u32_at = |at: usize| -> Option<u32> {
        let b: [u8; 4] = tiff.get(at..at.checked_add(4)?)?.try_into().ok()?;
        Some(if little {
            u32::from_le_bytes(b)
        } else {
            u32::from_be_bytes(b)
        })
    };
    // The value of `tag` in the directory at `dir` (a 2-byte or 4-byte number).
    let value = |dir: usize, tag: u16| -> Option<u32> {
        let count = usize::from(u16_at(dir)?);
        let entry = (0..count)
            .map(|i| dir + 2 + i * 12)
            .find(|&e| u16_at(e) == Some(tag))?;
        if u16_at(entry + 2)? == 3 {
            u16_at(entry + 8).map(u32::from)
        } else {
            u32_at(entry + 8)
        }
    };

    // The first directory describes the photo, the second one the preview.
    let first = u32_at(4)? as usize;
    let orientation = value(first, 0x0112).unwrap_or(1) as u8;
    let count = usize::from(u16_at(first)?);
    let second = u32_at(first.checked_add(2 + count * 12)?)? as usize;
    if second == 0 {
        return None;
    }
    let start = value(second, 0x0201)? as usize;
    let len = value(second, 0x0202)? as usize;
    Some((tiff.get(start..start.checked_add(len)?)?, orientation))
}

#[cfg(test)]
mod tests {
    use super::*;

    /// A tiny EXIF block: orientation 6 in the first directory, then a preview in the second.
    fn exif_with(preview: &[u8]) -> Vec<u8> {
        let mut t = b"II*\0".to_vec();
        t.extend(8u32.to_le_bytes());
        let entry = |t: &mut Vec<u8>, tag: u16, kind: u16, value: u32| {
            t.extend(tag.to_le_bytes());
            t.extend(kind.to_le_bytes());
            t.extend(1u32.to_le_bytes());
            t.extend(value.to_le_bytes());
        };
        t.extend(1u16.to_le_bytes()); // first directory, at 8
        entry(&mut t, 0x0112, 3, 6);
        t.extend(26u32.to_le_bytes());
        t.extend(2u16.to_le_bytes()); // second directory, at 26
        entry(&mut t, 0x0201, 4, 56);
        entry(&mut t, 0x0202, 4, preview.len() as u32);
        t.extend(0u32.to_le_bytes());
        t.extend(preview); // at 56
        t
    }

    #[test]
    fn finds_the_preview_orientation_and_size() {
        let exif = exif_with(b"abc");
        let mut jpg = vec![0xFF, 0xD8, 0xFF, 0xE1];
        jpg.extend((exif.len() as u16 + 8).to_be_bytes());
        jpg.extend(b"Exif\0\0");
        jpg.extend(&exif);
        jpg.extend([0xFF, 0xC0, 0, 7, 8, 0, 100, 0, 200]); // 200 x 100
        jpg.extend([0xFF, 0xDA]);

        let found = find(&jpg).unwrap();

        assert_eq!(found.jpeg, b"abc");
        assert_eq!(found.orientation, 6);
        assert_eq!(found.size, Some((200, 100)));
    }

    #[test]
    fn damaged_or_missing_data_gives_nothing_instead_of_crashing() {
        assert!(find(b"").is_none());
        assert!(find(&[0xFF, 0xD8, 0xFF, 0xE1, 0xFF, 0xFF]).is_none());
        let exif = exif_with(b"abc");
        for cut in 0..exif.len() {
            assert!(parse_exif(&exif[..cut]).is_none());
        }
    }
}
