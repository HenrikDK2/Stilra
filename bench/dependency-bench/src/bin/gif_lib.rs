use dependency_bench::{data, run};

fn main() {
    let bytes = data("gif-256.gif");
    run("lib gif-0.14.2 gif-256", || {
        let mut options = gif::DecodeOptions::new();
        options.set_color_output(gif::ColorOutput::RGBA);
        let mut decoder = options.read_info(&bytes[..]).unwrap();
        decoder
            .read_next_frame()
            .unwrap()
            .map(|f| dependency_bench::pack_rgba(&f.buffer).len())
    });
}
