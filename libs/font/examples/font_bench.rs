use std::{hint::black_box, time::Instant};
use stilra_font::{Face, Font, Layout};

fn measure(label: &str, count: usize, mut work: impl FnMut(usize)) {
    let start = Instant::now();

    for i in 0..count {
        work(i);
    }

    println!(
        "{label} {:.3} us",
        start.elapsed().as_secs_f64() * 1e6 / count as f64
    );
}

fn main() {
    let data = &include_bytes!("../tests/fixtures/NotoSans.ttf")[..];
    let font = Font::parse(data).unwrap();
    let chars = b"abcdefghijklmnopqrstuvwxyzABCDEFGHIJKLMN";
    let text = std::str::from_utf8(chars).unwrap();
    assert_eq!(text.len(), 40);

    for px in [13., 46.] {
        let face = Face::new(&font, px, 400, false).unwrap();
        measure(&format!("raster {px}px"), 4000, |i| {
            let glyph = font.glyph(chars[i % chars.len()] as char).unwrap();
            black_box(face.raster(glyph, (i % 4) as u8, false).unwrap());
        });
    }

    let prepare = || Layout::new(vec![Face::new(&font, 13., 400, false).unwrap()]).unwrap();
    measure("layout cold", 2000, |_| {
        black_box(prepare().line(black_box(text)));
    });
    let layout = prepare();
    measure("layout warm", 2000, |_| {
        black_box(layout.line(black_box(text)));
    });
}
