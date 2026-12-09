//! Where the overlay goes on the game's monitor.

use crate::settings::Corner;

/// Gap between the overlay and the screen edge, in logical pixels.
pub const MARGIN: f64 = 16.0;
/// The overlay's width in logical pixels; its height follows its content.
pub const WIDTH: f64 = 264.0;

/// Top-left position in physical pixels for an overlay of `size` (physical) on `monitor` (left, top, right,
/// bottom; physical), at `scale` (DPI scale factor).
pub fn place(corner: Corner, monitor: (i32, i32, i32, i32), size: (u32, u32), scale: f64) -> (i32, i32) {
    let margin = (MARGIN * scale).round() as i32;
    let (l, t, r, b) = monitor;
    let (w, h) = (size.0 as i32, size.1 as i32);
    let x = match corner {
        Corner::TopLeft | Corner::BottomLeft => l + margin,
        Corner::TopRight | Corner::BottomRight => r - margin - w,
    };
    let y = match corner {
        Corner::TopLeft | Corner::TopRight => t + margin,
        Corner::BottomLeft | Corner::BottomRight => b - margin - h,
    };
    (x, y)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn corners_on_a_scaled_secondary_monitor() {
        // A 2560×1440 monitor to the right of the primary, at 150%: margin 24 px, overlay 396×300 px.
        let mon = (1920, 0, 4480, 1440);
        assert_eq!(place(Corner::TopLeft, mon, (396, 300), 1.5), (1944, 24));
        assert_eq!(place(Corner::TopRight, mon, (396, 300), 1.5), (4060, 24));
        assert_eq!(place(Corner::BottomLeft, mon, (396, 300), 1.5), (1944, 1116));
        assert_eq!(place(Corner::BottomRight, mon, (396, 300), 1.5), (4060, 1116));
    }
}
