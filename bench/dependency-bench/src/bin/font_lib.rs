use dependency_bench::{data, lines, run};
use std::collections::BTreeSet;

fn main() {
    let bytes = data("NotoSans.ttf");
    let lines = lines();
    run("lib ttf-parser+rustybuzz+fontdue font-parse", || {
        let f = rustybuzz::Face::from_slice(&bytes, 0).unwrap();
        let g = fontdue::Font::from_bytes(&bytes[..], fontdue::FontSettings::default()).unwrap();
        f.units_per_em() as usize + g.glyph_count() as usize
    });
    let face = rustybuzz::Face::from_slice(&bytes, 0).unwrap();
    let font = fontdue::Font::from_bytes(&bytes[..], fontdue::FontSettings::default()).unwrap();
    let shape = |line: &str| {
        let mut buffer = rustybuzz::UnicodeBuffer::new();
        buffer.push_str(line);
        let out = rustybuzz::shape(&face, &[], buffer);
        let mut x = 0i32;
        for p in out.glyph_positions() {
            x += p.x_advance;
        }
        (
            out.glyph_infos()
                .iter()
                .map(|i| i.glyph_id as u16)
                .collect::<Vec<_>>(),
            x,
        )
    };
    run(
        "lib ttf-parser+rustybuzz+fontdue font-shape-400-lines-14px",
        || lines.iter().map(|l| shape(l).0.len()).sum::<usize>(),
    );
    let ids: BTreeSet<u16> = lines.iter().flat_map(|l| shape(l).0).collect();
    eprintln!(
        "lib bitmap bytes {}",
        ids.iter()
            .map(|&id| font.rasterize_indexed(id, 14.).1.len())
            .sum::<usize>()
    );
    run(
        "lib ttf-parser+rustybuzz+fontdue font-raster-unique-glyphs-14px",
        || {
            ids.iter()
                .map(|&id| font.rasterize_indexed(id, 14.).1.len())
                .sum::<usize>()
        },
    );
    if std::env::var("BENCH_CASE").is_err() {
        println!("lib unique_glyphs={}", ids.len());
    }
}
