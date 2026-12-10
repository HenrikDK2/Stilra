use dependency_bench::{data, run};
use resvg::{tiny_skia, usvg};

fn render(source: &str, size: u32) -> Option<usize> {
    let tree = usvg::Tree::from_str(
        source,
        &usvg::Options::default(),
        &usvg::Resolvers::default(),
    )
    .ok()?;
    let s = tree.size();
    let scale = (size as f32 / s.width()).min(size as f32 / s.height());
    let mut pixmap = tiny_skia::Pixmap::new(size, size)?;
    resvg::render(
        &tree,
        tiny_skia::Transform::from_scale(scale, scale),
        &mut pixmap.as_mut(),
    );
    Some(pixmap.data().len())
}

fn main() {
    let files: Vec<String> = (1..=300)
        .filter_map(|i| String::from_utf8(data(&format!("svg/{i}.svg"))).ok())
        .collect();
    for size in [24u32, 64, 256] {
        run(&format!("lib resvg-0.51.0 svg-300-icons-{size}px"), || {
            files.iter().filter(|s| render(s, size).is_some()).count()
        });
    }
    let ok = files.iter().filter(|s| render(s, 64).is_some()).count();
    if std::env::var("BENCH_CASE").is_err() {
        println!("lib rendered_ok={ok}/{}", files.len());
    }
}
