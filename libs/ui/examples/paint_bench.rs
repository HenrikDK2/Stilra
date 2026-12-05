//! Time one panel-like frame: cold (first draw,
//! includes font load and glyph raster) then steady state (everything cached).
//! Run `cargo run --release -p stilra-ui --example paint_bench`.

use std::time::Instant;
use stilra_ui::{Painter, Rect, Shapes, Text, Theme, text::Style};

const WIDTH: i32 = 480;
const HEIGHT: i32 = 640;
const SCALE: i32 = 2;
const ROWS: i32 = 14;
const TITLES: [&str; 7] = [
    "Wi-Fi",
    "Bluetooth",
    "Output volume",
    "Brightness",
    "Do not disturb",
    "Night light",
    "Battery 87%",
];

/// `SKIP` env var: letters of the parts to leave out (f fill, r ring, l label),
/// to time each part by difference.
fn frame(painter: &mut Painter, text: &mut Text, theme: &Theme) {
    let skip = std::env::var("SKIP").unwrap_or_default();

    for row in 0..ROWS {
        let rect = Rect::new(12, 12 + row * 44, WIDTH - 24, 40);

        if !skip.contains('f') {
            painter.fill(rect, 10, theme.card);
        }

        if !skip.contains('r') {
            painter.ring(rect, 10, 1, theme.border);
        }

        if !skip.contains('l') {
            let label = Rect::new(24, rect.y, WIDTH - 48, 40);
            let title = TITLES[row as usize % TITLES.len()];
            let style = Style::new(14, 400);

            painter.label_left(text, title, style, label, theme.text1);
        }
    }
}

fn main() {
    let theme = Theme::base(true);
    let mut shapes = Shapes::default();
    let mut text = Text::new("Noto Sans", "Noto Sans Mono");
    let mut pixels = vec![0; (WIDTH * SCALE * HEIGHT * SCALE) as usize];

    for pass in ["cold", "warm 1", "warm 2"] {
        let start = Instant::now();
        let mut painter = Painter::new(&mut pixels, (WIDTH, HEIGHT), SCALE, &mut shapes);
        frame(&mut painter, &mut text, &theme);

        println!("{pass}: {:.0} us", start.elapsed().as_secs_f64() * 1e6,);
    }

    // Stays equal across pure speed changes.
    let checksum = pixels.iter().fold(0u64, |sum, &pixel| {
        sum.wrapping_mul(31).wrapping_add(u64::from(pixel))
    });
    println!("checksum {checksum:016x}");

    let runs = 200;
    let start = Instant::now();

    for _ in 0..runs {
        let mut painter = Painter::new(&mut pixels, (WIDTH, HEIGHT), SCALE, &mut shapes);
        frame(&mut painter, &mut text, &theme);
    }

    println!(
        "steady: {:.1} us/frame",
        start.elapsed().as_secs_f64() * 1e6 / f64::from(runs)
    );
}
