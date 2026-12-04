use shared_raster::{Canvas, Color, FillRule, Icon, IconKind, Mask, Path, Rect, Shadow};
use std::hint::black_box;
use std::time::Instant;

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

    // CSS shadow blur 50px corresponds to sigma 25. Include transparent
    // padding so the timed draw includes the complete shadow footprint.
    let padding = 80;
    let width = 412 + padding * 2;
    let height = 1424 + padding * 2 + 18;
    let mut pixels = vec![0; width * height];
    let mut canvas = Canvas::new(&mut pixels, width as u32, height as u32, width);
    let mut glass = Mask::new(412, 1424);
    let mut shadow = Mask::new(width, height);
    let mut glass_path = Path::new();
    glass_path.rounded_rect(0., 0., 412., 1424., [24.; 4]);
    let mut shadow_path = Path::new();
    shadow_path.rounded_rect(padding as f32, padding as f32 + 18., 412., 1424., [24.; 4]);

    measure("glass mask fill", 100, || {
        glass.fill(&glass_path, FillRule::NonZero);
        black_box(&glass.pixels);
    });
    measure("glass composite", 100, || {
        canvas.composite(&glass, 80, 80, Color::from_rgba(0x14161cc7));
        black_box(&canvas);
    });
    measure("shadow build", 10, || {
        shadow.shadow(&shadow_path, 25.);
        black_box(&shadow.pixels);
    });

    let mut cached = Shadow::default();
    measure("shadow cache hit", 1000, || {
        black_box(cached.get(width, height, &shadow_path, 25.));
    });
    measure("412x1424 glass + shadow", 10, || {
        let shadow = cached.get(width, height, &shadow_path, 25.);
        canvas.composite(shadow, 0, 0, Color::from_rgba(0x00000073));
        glass.fill(&glass_path, FillRule::NonZero);
        canvas.composite(
            &glass,
            padding as i32,
            padding as i32,
            Color::from_rgba(0x14161cc7),
        );
        black_box(&canvas);
    });
    black_box(&pixels);
}
