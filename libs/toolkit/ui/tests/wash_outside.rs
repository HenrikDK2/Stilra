//! The scrim wash covers exactly the pixels outside the hole.

use stilra_ui::{Rect, Rgba, wash_outside};

const WIDTH: i32 = 7;
const HEIGHT: i32 = 6;

fn washed(hole: Option<Rect>) -> Vec<u32> {
    let mut pixels = vec![0; (WIDTH * HEIGHT) as usize];
    let rgba = Rgba {
        red: 255,
        green: 255,
        blue: 255,
        alpha: 255,
    };

    wash_outside(&mut pixels, WIDTH, hole, rgba);
    pixels
}

#[test]
fn matches_the_per_pixel_definition() {
    let holes = [
        None,
        Some(Rect::new(2, 1, 3, 2)),
        Some(Rect::new(-3, -2, 5, 4)),
        Some(Rect::new(5, 4, 10, 10)),
        Some(Rect::new(0, 0, WIDTH, HEIGHT)),
        Some(Rect::new(3, 3, 0, 2)),
        Some(Rect::new(20, 1, 2, 2)),
    ];

    for hole in holes {
        let actual = washed(hole);
        let rect = hole.unwrap_or_default();

        for y in 0..HEIGHT {
            for x in 0..WIDTH {
                let pixel = actual[(y * WIDTH + x) as usize];
                let expected = if rect.contains(x, y) { 0 } else { u32::MAX };

                assert_eq!(pixel, expected, "hole {hole:?} at {x},{y}");
            }
        }
    }
}
