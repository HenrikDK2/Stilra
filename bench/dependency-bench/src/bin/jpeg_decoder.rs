use dependency_bench::{data, run};

fn main() {
    for (case, file) in [
        ("jpeg-baseline-1920x1080", "photo-base.jpg"),
        ("jpeg-progressive-1920x1080", "photo-prog.jpg"),
    ] {
        let bytes = data(file);
        run(&format!("lib jpeg-decoder-0.3.2 {case}"), || {
            let mut decoder = jpeg_decoder::Decoder::new(&bytes[..]);
            dependency_bench::pack_rgb(&decoder.decode().unwrap()).len()
        });
    }
}
