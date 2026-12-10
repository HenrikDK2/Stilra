use dependency_bench::{data, run};

fn main() {
    let files: Vec<String> = (1..=300)
        .filter_map(|i| String::from_utf8(data(&format!("svg/{i}.svg"))).ok())
        .collect();
    for size in [24u32, 64, 256] {
        run(&format!("own svg-300-icons-{size}px"), || {
            let ok = files
                .iter()
                .filter(|s| stilra_svg::render(s, size, size).is_ok())
                .count();
            ok
        });
    }
    let ok = files
        .iter()
        .filter(|s| stilra_svg::render(s, 64, 64).is_ok())
        .count();
    if std::env::var("BENCH_CASE").is_err() {
        println!("own rendered_ok={ok}/{}", files.len());
    }
}
