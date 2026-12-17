//! Video orientation: turning the "display matrix" (or the old `rotate` tag) that phones store in
//! their videos into quarter turns, and working out how to draw a rotated picture.
//!
//! This has no FFmpeg or egui in it, so it is compiled and tested in every build, even though
//! only the `video` build uses it.
//!
//! A "quarter turn" count is how many 90-degree turns **clockwise** the stored picture needs to
//! look upright: 0 = as stored, 1 = 90 degrees, 2 = 180, 3 = 270.

/// Snaps an angle in degrees (clockwise) to whole quarter turns. Angles that are not close to a
/// multiple of 90 degrees give `None`, so a skewed or odd matrix is ignored rather than guessed at.
pub fn quarter_turns_from_degrees(deg: f64) -> Option<u8> {
    if !deg.is_finite() {
        return None;
    }
    let quarters = (deg / 90.0).round();
    if (deg - quarters * 90.0).abs() > 5.0 {
        return None;
    }
    Some((quarters as i64).rem_euclid(4) as u8)
}

/// Reads the nine 32-bit numbers of a display matrix from the raw bytes FFmpeg stores
/// (native byte order, 36 bytes).
pub fn matrix_from_bytes(data: &[u8]) -> Option<[i32; 9]> {
    if data.len() < 36 {
        return None;
    }
    let mut matrix = [0i32; 9];
    let (chunks, _) = data.as_chunks::<4>();
    for (slot, chunk) in matrix.iter_mut().zip(chunks) {
        *slot = i32::from_ne_bytes(*chunk);
    }
    Some(matrix)
}

/// The clockwise quarter turns a display matrix asks for. The matrix is FFmpeg's 3x3 transform in
/// 16.16 fixed point: entries 0 and 1 are the top row, 3 and 4 the middle row. A flip (mirrored
/// video) is not handled; only the rotation part is used.
pub fn quarter_turns_from_matrix(m: [i32; 9]) -> Option<u8> {
    let f = |v: i32| f64::from(v) / 65536.0;
    let scale_x = f(m[0]).hypot(f(m[3]));
    let scale_y = f(m[1]).hypot(f(m[4]));
    if scale_x == 0.0 || scale_y == 0.0 {
        return None;
    }
    let clockwise = (f(m[1]) / scale_y).atan2(f(m[0]) / scale_x).to_degrees();
    quarter_turns_from_degrees(clockwise)
}

/// The old `rotate` metadata tag (a number of degrees clockwise, as text such as "90").
pub fn quarter_turns_from_tag(tag: &str) -> Option<u8> {
    tag.trim()
        .parse::<f64>()
        .ok()
        .and_then(quarter_turns_from_degrees)
}

/// The size a picture of `size` (width, height) takes up on screen after `turns` quarter turns:
/// width and height swap for 90 and 270 degrees.
pub fn display_size(size: (f32, f32), turns: u8) -> (f32, f32) {
    if turns % 2 == 1 {
        (size.1, size.0)
    } else {
        size
    }
}

/// Shrinks `size` to fit inside `avail`, keeping its shape. Never enlarges (like `shrink_to_fit`).
pub fn fit_inside(size: (f32, f32), avail: (f32, f32)) -> (f32, f32) {
    if size.0 <= 0.0 || size.1 <= 0.0 {
        return (0.0, 0.0);
    }
    let scale = (avail.0 / size.0).min(avail.1 / size.1).clamp(0.0, 1.0);
    (size.0 * scale, size.1 * scale)
}

/// Texture coordinates for the four corners of the on-screen rectangle, in the order top-left,
/// top-right, bottom-right, bottom-left, so the picture appears turned `turns` quarter turns
/// clockwise.
pub fn uv_corners(turns: u8) -> [[f32; 2]; 4] {
    // The texture's own corners, in the same order.
    const BASE: [[f32; 2]; 4] = [[0.0, 0.0], [1.0, 0.0], [1.0, 1.0], [0.0, 1.0]];
    let k = usize::from(turns % 4);
    std::array::from_fn(|i| BASE[(i + 4 - k) % 4])
}

#[cfg(test)]
mod tests {
    use super::*;

    const ONE: i32 = 1 << 16;
    const W: i32 = 1 << 30; // the matrix's last entry

    #[test]
    fn angles_snap_to_quarter_turns() {
        assert_eq!(quarter_turns_from_degrees(0.0), Some(0));
        assert_eq!(quarter_turns_from_degrees(90.0), Some(1));
        assert_eq!(quarter_turns_from_degrees(180.0), Some(2));
        assert_eq!(quarter_turns_from_degrees(270.0), Some(3));
        assert_eq!(quarter_turns_from_degrees(-90.0), Some(3));
        assert_eq!(quarter_turns_from_degrees(-180.0), Some(2));
        assert_eq!(quarter_turns_from_degrees(360.0), Some(0));
        assert_eq!(quarter_turns_from_degrees(91.5), Some(1)); // a little off is still a quarter turn
    }

    #[test]
    fn odd_angles_are_ignored() {
        assert_eq!(quarter_turns_from_degrees(45.0), None);
        assert_eq!(quarter_turns_from_degrees(f64::NAN), None);
        assert_eq!(quarter_turns_from_degrees(f64::INFINITY), None);
    }

    #[test]
    fn display_matrices_give_clockwise_quarter_turns() {
        let identity = [ONE, 0, 0, 0, ONE, 0, 0, 0, W];
        // The matrix phones write for a portrait video that is stored sideways.
        let cw90 = [0, ONE, 0, -ONE, 0, 0, 0, 0, W];
        let r180 = [-ONE, 0, 0, 0, -ONE, 0, 0, 0, W];
        let cw270 = [0, -ONE, 0, ONE, 0, 0, 0, 0, W];

        assert_eq!(quarter_turns_from_matrix(identity), Some(0));
        assert_eq!(quarter_turns_from_matrix(cw90), Some(1));
        assert_eq!(quarter_turns_from_matrix(r180), Some(2));
        assert_eq!(quarter_turns_from_matrix(cw270), Some(3));
    }

    #[test]
    fn broken_matrices_are_ignored() {
        assert_eq!(quarter_turns_from_matrix([0; 9]), None);
        // A 45 degree turn is not a quarter turn.
        let diagonal = 46341; // 0.7071 in 16.16 fixed point
        let skewed = [diagonal, diagonal, 0, -diagonal, diagonal, 0, 0, 0, W];
        assert_eq!(quarter_turns_from_matrix(skewed), None);
    }

    #[test]
    fn matrix_bytes_round_trip() {
        let matrix = [0, ONE, 0, -ONE, 0, 0, 0, 0, W];
        let bytes: Vec<u8> = matrix.iter().flat_map(|v| v.to_ne_bytes()).collect();
        assert_eq!(matrix_from_bytes(&bytes), Some(matrix));
        assert_eq!(matrix_from_bytes(&bytes[..35]), None); // too short
        assert_eq!(matrix_from_bytes(&[]), None);
    }

    #[test]
    fn the_old_rotate_tag_is_understood() {
        assert_eq!(quarter_turns_from_tag("90"), Some(1));
        assert_eq!(quarter_turns_from_tag(" 180 "), Some(2));
        assert_eq!(quarter_turns_from_tag("270"), Some(3));
        assert_eq!(quarter_turns_from_tag("-90"), Some(3));
        assert_eq!(quarter_turns_from_tag("0"), Some(0));
        assert_eq!(quarter_turns_from_tag("sideways"), None);
        assert_eq!(quarter_turns_from_tag(""), None);
    }

    #[test]
    fn sideways_turns_swap_width_and_height() {
        assert_eq!(display_size((1920.0, 1080.0), 0), (1920.0, 1080.0));
        assert_eq!(display_size((1920.0, 1080.0), 1), (1080.0, 1920.0));
        assert_eq!(display_size((1920.0, 1080.0), 2), (1920.0, 1080.0));
        assert_eq!(display_size((1920.0, 1080.0), 3), (1080.0, 1920.0));
    }

    #[test]
    fn a_picture_shrinks_to_fit_but_never_grows() {
        // A portrait video (stored 1920x1080, turned once) in an 800x600 area is limited by its height.
        let shown = display_size((1920.0, 1080.0), 1);
        let (w, h) = fit_inside(shown, (800.0, 600.0));
        assert!((h - 600.0).abs() < 1e-3);
        assert!((w - 337.5).abs() < 1e-3);

        // A small picture in a big area stays as it is.
        assert_eq!(fit_inside((100.0, 50.0), (800.0, 600.0)), (100.0, 50.0));
        // Nothing to draw.
        assert_eq!(fit_inside((0.0, 50.0), (800.0, 600.0)), (0.0, 0.0));
    }

    #[test]
    fn texture_corners_turn_clockwise() {
        let up = uv_corners(0);
        assert_eq!(up, [[0.0, 0.0], [1.0, 0.0], [1.0, 1.0], [0.0, 1.0]]);

        // One turn clockwise: the texture's bottom-left corner ends up at the top-left of the screen.
        let one = uv_corners(1);
        assert_eq!(one[0], [0.0, 1.0]);
        assert_eq!(one[1], [0.0, 0.0]);

        // Two turns: upside down, so top-left shows the texture's bottom-right.
        assert_eq!(uv_corners(2)[0], [1.0, 1.0]);
        // Four turns is a full circle.
        assert_eq!(uv_corners(4), up);
    }
}
