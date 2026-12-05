use std::hint::black_box;
use std::time::Instant;
use stilra_raster::{Canvas, Color, FillRule, Icon, IconKind, Mask, Path, Rect, Shadow};

/// Panel glass size in pixels and its corner radius.
const PANEL_WIDTH: usize = 412;
const PANEL_HEIGHT: usize = 1424;
const PANEL_RADIUS: f32 = 24.;

/// CSS shadow blur 50px corresponds to sigma 25.
const SHADOW_SIGMA: f32 = 25.;

/// Transparent margin around the panel that holds the complete shadow footprint.
const SHADOW_PADDING: usize = 80;

/// Downward offset of the shadow below the panel.
const SHADOW_OFFSET_Y: usize = 18;

/// Run `draw` once to warm caches, then print its mean time over `iterations`.
fn measure(label: &str, iterations: u32, mut draw: impl FnMut()) {
    draw();
    let start = Instant::now();

    for _ in 0..iterations {
        draw();
    }

    let micros = start.elapsed().as_secs_f64() * 1e6 / f64::from(iterations);
    println!("{label}: {micros:.2} us");
}

#[test]
#[ignore = "release microbenchmark"]
fn panel_draws() {
    // Icon draws: cache hits first, then a level change that re-rasterizes every draw.
    for size in [16, 24] {
        let mut pixels = vec![0; size * size];
        let mut canvas = Canvas::new(&mut pixels, size as u32, size as u32, size);
        let rect = Rect::new(0, 0, size as u32, size as u32);
        measure(&format!("Wi-Fi {size}px"), 100, || {
            Icon::draw(
                black_box(&mut canvas),
                IconKind::Wifi(3),
                rect,
                Color(0xffffffff),
            );
        });
        let mut level = 3;
        measure(&format!("Wi-Fi {size}px raster + blit"), 100, || {
            level = 7 - level;
            Icon::draw(&mut canvas, IconKind::Wifi(level), rect, Color(0xffffffff));
        });
        black_box(&pixels);
    }

    // App icon draws: a cached premultiplied raster against resampling a straight one.
    for side in [32usize, 64] {
        let icon: Vec<u32> = (0..side * side)
            .map(|index| {
                if index % 7 == 0 {
                    0x80404040
                } else {
                    0xff3060c0
                }
            })
            .collect();
        let mut pixels = vec![0; side * side];
        let mut canvas = Canvas::new(&mut pixels, side as u32, side as u32, side);
        measure(&format!("premultiplied icon {side}px"), 1000, || {
            canvas.draw_premultiplied(black_box(&icon), side, side, 0, 0);
        });
        let area = Rect::new(0, 0, side as u32, side as u32);
        measure(&format!("resampled icon {side}px"), 1000, || {
            canvas.blit(black_box(&icon), side, side, area);
        });
        black_box(&pixels);
    }

    // Size the canvas so the timed draw includes the complete shadow footprint.
    let width = PANEL_WIDTH + SHADOW_PADDING * 2;
    let height = PANEL_HEIGHT + SHADOW_PADDING * 2 + SHADOW_OFFSET_Y;
    let mut pixels = vec![0; width * height];
    let mut canvas = Canvas::new(&mut pixels, width as u32, height as u32, width);
    let mut glass = Mask::new(PANEL_WIDTH, PANEL_HEIGHT);
    let mut shadow = Mask::new(width, height);

    let mut glass_path = Path::new();
    glass_path.rounded_rect(
        0.,
        0.,
        PANEL_WIDTH as f32,
        PANEL_HEIGHT as f32,
        [PANEL_RADIUS; 4],
    );
    let mut shadow_path = Path::new();
    shadow_path.rounded_rect(
        SHADOW_PADDING as f32,
        SHADOW_PADDING as f32 + SHADOW_OFFSET_Y as f32,
        PANEL_WIDTH as f32,
        PANEL_HEIGHT as f32,
        [PANEL_RADIUS; 4],
    );

    measure("glass mask fill", 100, || {
        glass.fill(&glass_path, FillRule::NonZero);
        black_box(&glass.pixels);
    });
    measure("glass composite", 100, || {
        let offset = SHADOW_PADDING as i32;
        canvas.composite(&glass, offset, offset, Color::from_rgba(0x14161cc7));
        black_box(&canvas);
    });
    measure("shadow build", 10, || {
        shadow.shadow(&shadow_path, SHADOW_SIGMA);
        black_box(&shadow.pixels);
    });

    let mut cached = Shadow::default();
    measure("shadow cache hit", 1000, || {
        black_box(cached.get(width, height, &shadow_path, SHADOW_SIGMA));
    });
    measure("412x1424 glass + shadow", 10, || {
        let shadow = cached.get(width, height, &shadow_path, SHADOW_SIGMA);
        canvas.composite(shadow, 0, 0, Color::from_rgba(0x00000073));
        glass.fill(&glass_path, FillRule::NonZero);
        canvas.composite(
            &glass,
            SHADOW_PADDING as i32,
            SHADOW_PADDING as i32,
            Color::from_rgba(0x14161cc7),
        );
        black_box(&canvas);
    });
    black_box(&pixels);
}
