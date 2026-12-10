use dependency_bench::{data, lines, run};
use std::collections::BTreeSet;
use stilra_font::{Face, Font, GlyphCache, Layout};

fn main() {
    let bytes = data("NotoSans.ttf");
    let lines = lines();
    run("own font-parse", || Font::parse(bytes.clone()).is_some());
    let font = Font::parse(bytes.clone()).unwrap();
    let face = Face::new(&font, 14., 400, false).unwrap();
    let layout = Layout::new(vec![face]).unwrap();
    run("own font-shape-400-lines-14px", || {
        lines
            .iter()
            .map(|l| layout.line(l).glyphs.len())
            .sum::<usize>()
    });
    let ids: BTreeSet<u16> = lines
        .iter()
        .flat_map(|l| layout.line(l).glyphs.into_iter().map(|g| g.id))
        .collect();
    run("own font-raster-unique-glyphs-14px", || {
        let mut cache = GlyphCache::new(1 << 22);
        let face = layout.face(0).unwrap();
        ids.iter()
            .filter(|&&id| cache.get(face, id, 0, false).is_some())
            .count()
    });
    if std::env::var("BENCH_CASE").is_err() {
        println!("own unique_glyphs={}", ids.len());
    }
}
