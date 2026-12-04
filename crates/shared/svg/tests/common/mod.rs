//! Helpers shared by the SVG rendering tests.

use shared_svg::{Pixmap, render};

pub const SIZE: u32 = 16;

pub fn svg(body: &str) -> String {
    format!(
        r##"<svg xmlns="http://www.w3.org/2000/svg"
 xmlns:xlink="http://www.w3.org/1999/xlink" width="16" height="16">{body}</svg>"##
    )
}

pub fn draw(body: &str) -> Pixmap {
    render(&svg(body), SIZE, SIZE).expect("fixture renders")
}

/// Straight-alpha `[red, green, blue, alpha]` at `(x, y)`.
pub fn pixel(pixmap: &Pixmap, x: u32, y: u32) -> [u32; 4] {
    let value = pixmap.pixels[(y * pixmap.width + x) as usize];
    let alpha = value >> 24;
    let straight = |shift: u32| {
        let premultiplied = ((value >> shift) & 255) * 255 + alpha / 2;

        premultiplied.checked_div(alpha).unwrap_or(0)
    };

    [straight(16), straight(8), straight(0), alpha]
}

pub fn close(actual: [u32; 4], expected: [u32; 4], tolerance: u32) -> bool {
    actual
        .iter()
        .zip(expected)
        .all(|(&a, e)| a.abs_diff(e) <= tolerance)
}

#[track_caller]
pub fn assert_pixel(pixmap: &Pixmap, x: u32, y: u32, expected: [u32; 4]) {
    let actual = pixel(pixmap, x, y);
    assert!(
        close(actual, expected, 3),
        "pixel ({x}, {y}) is {actual:?}, expected {expected:?}"
    );
}

pub const RED: [u32; 4] = [255, 0, 0, 255];
pub const GREEN: [u32; 4] = [0, 255, 0, 255];
pub const BLUE: [u32; 4] = [0, 0, 255, 255];
pub const CLEAR: [u32; 4] = [0, 0, 0, 0];
