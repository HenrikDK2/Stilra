//! Time the icon pipeline for the default dock apps: resolver build, each
//! icon's lookup steps, and totals. Run `cargo run --release -p stilra-icons
//! --example icon_bench`.

use std::time::Instant;
use stilra_icons::Icons;
use stilra_raster::Canvas;

const APPS: [&str; 7] = [
    "firefox",
    "foot",
    "org.kde.dolphin",
    "code",
    "discord",
    "steam",
    "no-such-app-icon",
];
const SIZE: u32 = 40;

fn main() {
    let mut icons = Icons::default();
    let mut pixels = [0; (SIZE * SIZE) as usize];
    let mut canvas = Canvas::new(&mut pixels, SIZE, SIZE, SIZE as usize);
    let start = Instant::now();

    for app in APPS {
        assert!(!icons.paint(&mut canvas, app, SIZE, 1, (0, 0)));
    }

    let mut steps = 0;
    let mut resolver_us = None;
    let mut last = Instant::now();

    while icons.has_pending() {
        let finished = icons.load_next();
        steps += 1;

        if resolver_us.is_none() {
            resolver_us = Some(last.elapsed().as_secs_f64() * 1e6);
        }

        if let Some(app) = finished {
            println!(
                "{:>9.0} us  {}",
                last.elapsed().as_secs_f64() * 1e6,
                app.as_deref().unwrap_or("(missing)")
            );
            last = Instant::now();
        }
    }

    println!(
        "resolver build step {:.0} us; total {:.0} us in {steps} steps; retained {} B",
        resolver_us.unwrap_or(0.0),
        start.elapsed().as_secs_f64() * 1e6,
        icons.retained_bytes()
    );
}
