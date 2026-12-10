use dependency_bench::{data, lines, run};
use harfrust::{Buffer, Font, ShapeOptions, ShaperFont};

fn main() {
    let bytes = data("NotoSans.ttf");
    let lines = lines();
    run("lib harfrust-0.16.2 font-parse", || {
        let font = Font::new(bytes.clone(), 0).unwrap();
        ShaperFont::new(&font).normalized_coords().len()
    });
    let font = Font::new(bytes.clone(), 0).unwrap();
    let shaper = ShaperFont::new(&font);
    run("lib harfrust-0.16.2 font-shape-400-lines-14px", || {
        lines
            .iter()
            .map(|l| {
                let mut buffer = Buffer::new();
                buffer.push_str(l);
                buffer.guess_segment_properties();
                harfrust::shape(&shaper, &mut buffer, ShapeOptions::new()).unwrap();
                buffer.glyph_infos().len()
            })
            .sum::<usize>()
    });
}
